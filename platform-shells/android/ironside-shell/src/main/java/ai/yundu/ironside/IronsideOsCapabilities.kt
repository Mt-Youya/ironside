package ai.yundu.ironside

import ai.yundu.ironside.generated.IronsideControlPlane
import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.CancellationSignal
import android.os.Looper
import android.os.PowerManager
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.security.KeyStore
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Real 8-domain native Android OS capabilities executor and governed bridge (ADR-0035).
 *
 * Implements Keystore AES-256-GCM encrypted SharedPreferences, BiometricManager/BiometricPrompt,
 * NotificationManager, ClipboardManager, ACTION_SEND Share sheet, ACTION_VIEW Deep Links +
 * pending queue, PackageManager runtime permissions, and Battery/Power/Connectivity snapshots.
 */
enum class IronsideOsErrorCode(val wireName: String) {
    DENIED("denied"),
    RESTRICTED("restricted"),
    PERMANENTLY_DENIED("permanently_denied"),
    CANCELLED("cancelled"),
    UNAVAILABLE("unavailable"),
    UNSUPPORTED("unsupported"),
    INVALID_INPUT("invalid_input"),
    INTERNAL("internal"),
}

data class IronsideOsDispatchResult(
    val rc: Int,
    val json: JSONObject?,
)

class IronsideOsCapabilitiesBridge(private val context: Context) {
    private val deepLinkLock = Any()
    private val pendingDeepLinks = ArrayList<JSONObject>()
    private var fcmPushToken: String? = null

    /** Optional Activity-bound picker launcher hook for SAF document / media pickers. */
    var onLaunchPicker: ((op: String, params: JSONObject) -> JSONObject?)? = null

    /** Registers a push notification token (e.g. FCM) for `request_push_token`. */
    fun setPushToken(token: String?) {
        synchronized(deepLinkLock) {
            fcmPushToken = token?.trim()?.takeIf { it.isNotEmpty() }
        }
    }

    /** Enqueues an inbound Activity `Intent.data` URI for `deep_links.consume_pending`. */
    fun enqueueIncomingUri(uri: Uri) {
        val scheme = (uri.scheme ?: "").lowercase()
        val record = JSONObject()
            .put("url", uri.toString())
            .put("scheme", scheme)
            .put("is_universal", scheme == "https" || scheme == "http")
        synchronized(deepLinkLock) {
            pendingDeepLinks.add(record)
        }
    }

    fun dispatchGovernedAction(
        handle: Long,
        action: String,
        actor: String = "human",
        params: JSONObject = JSONObject(),
    ): IronsideOsDispatchResult {
        val envelope = JSONObject()
            .put("action", action)
            .put("actor", actor)
            .put("params", params)
        val rc = IronsideControlPlane.dispatchOsCapabilityJson(handle, envelope.toString())
        val raw = IronsideControlPlane.takeOsCapabilityResultJson(handle)
        val parsed = raw?.let { runCatching { JSONObject(it) }.getOrNull() }
        return IronsideOsDispatchResult(rc, parsed)
    }

    /** Executes a canonical `CallbackOsCapabilityHost` JSON envelope using this bridge's Context. */
    fun executeNativeRequestJson(requestJson: String): String =
        executeNativeRequestJson(context, requestJson)

    /**
     * Executes a canonical `CallbackOsCapabilityHost` JSON envelope
     * `{"domain":"...","op":"...","params":{...}}` against real Android OS APIs.
     */
    fun executeNativeRequestJson(ctx: Context, requestJson: String): String {
        val root = try {
            JSONObject(requestJson)
        } catch (e: Exception) {
            return encodeError(IronsideOsErrorCode.INVALID_INPUT, "malformed JSON: ${e.message}")
        }
        val domain = root.optString("domain", "")
        val op = root.optString("op", "")
        val params = root.optJSONObject("params") ?: JSONObject()
        return when (domain) {
            "secure_storage" -> handleSecureStorage(ctx, op, params)
            "permissions" -> handlePermissions(ctx, op, params)
            "biometrics" -> handleBiometrics(ctx, op, params)
            "notifications" -> handleNotifications(ctx, op, params)
            "share_picker" -> handleSharePicker(ctx, op, params)
            "deep_links" -> handleDeepLinks(ctx, op, params)
            "clipboard" -> handleClipboard(ctx, op, params)
            "device_state" -> handleDeviceState(ctx, op)
            else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown domain: $domain")
        }
    }

    // --- 1. SecureStorage (AndroidKeyStore AES-256-GCM + private SharedPreferences) ---

    private fun handleSecureStorage(ctx: Context, op: String, params: JSONObject): String {
        val service = params.optString("service", "")
        val account = params.optString("account", "")
        if (!isValidIdentifier(service) || !isValidIdentifier(account)) {
            return encodeError(IronsideOsErrorCode.INVALID_INPUT, "invalid secure storage key")
        }
        val prefs = ctx.getSharedPreferences(PREFS_SECURE_STORAGE, Context.MODE_PRIVATE)
        val storageKey = "$service\u001F$account"
        return try {
            when (op) {
                "get" -> {
                    val encoded = prefs.getString(storageKey, null)
                        ?: return encodeOk(JSONObject().put("found", false))
                    val raw = Base64.decode(encoded, Base64.NO_WRAP)
                    if (raw.size <= GCM_IV_LEN) {
                        return encodeError(IronsideOsErrorCode.INTERNAL, "corrupted keystore entry")
                    }
                    val iv = raw.copyOfRange(0, GCM_IV_LEN)
                    val ciphertext = raw.copyOfRange(GCM_IV_LEN, raw.size)
                    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                    cipher.init(Cipher.DECRYPT_MODE, getOrCreateAesKey(), GCMParameterSpec(128, iv))
                    val plaintext = cipher.doFinal(ciphertext)
                    encodeOk(
                        JSONObject()
                            .put("found", true)
                            .put("secret_base64", Base64.encodeToString(plaintext, Base64.NO_WRAP))
                    )
                }
                "set" -> {
                    val secretBytes = when {
                        params.has("secret_base64") ->
                            Base64.decode(params.optString("secret_base64", ""), Base64.DEFAULT)
                        params.has("secret") ->
                            params.optString("secret", "").toByteArray(Charsets.UTF_8)
                        else -> return encodeError(IronsideOsErrorCode.INVALID_INPUT, "missing secret_base64")
                    }
                    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                    cipher.init(Cipher.ENCRYPT_MODE, getOrCreateAesKey())
                    val iv = cipher.iv
                    val encrypted = cipher.doFinal(secretBytes)
                    val combined = ByteArray(iv.size + encrypted.size)
                    System.arraycopy(iv, 0, combined, 0, iv.size)
                    System.arraycopy(encrypted, 0, combined, iv.size, encrypted.size)
                    prefs.edit()
                        .putString(storageKey, Base64.encodeToString(combined, Base64.NO_WRAP))
                        .apply()
                    encodeOk(JSONObject())
                }
                "delete" -> {
                    val existed = prefs.contains(storageKey)
                    if (existed) prefs.edit().remove(storageKey).apply()
                    encodeOk(JSONObject().put("deleted", existed))
                }
                else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown secure_storage op: $op")
            }
        } catch (e: Exception) {
            encodeError(IronsideOsErrorCode.INTERNAL, "keystore operation failed: ${e.message}")
        }
    }

    private fun getOrCreateAesKey(): SecretKey {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = ks.getKey(KEYSTORE_ALIAS, null) as? SecretKey
        if (existing != null) return existing
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            KEYSTORE_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        gen.init(spec)
        return gen.generateKey()
    }

    // --- 2. Permissions (PackageManager / Activity runtime check) ---

    private fun handlePermissions(ctx: Context, op: String, params: JSONObject): String {
        val perm = params.optString("permission", "")
        if (perm.isEmpty()) {
            return encodeError(IronsideOsErrorCode.INVALID_INPUT, "missing permission")
        }
        return when (op) {
            "check" -> encodeOk(JSONObject().put("status", checkPermissionStatus(ctx, perm)))
            "request" -> {
                val current = checkPermissionStatus(ctx, perm)
                if (current == "granted" || current == "unsupported") {
                    return encodeOk(JSONObject().put("status", current))
                }
                val androidPerm = mapToAndroidPermission(perm)
                    ?: return encodeOk(JSONObject().put("status", current))
                if (ctx is Activity) {
                    ctx.requestPermissions(arrayOf(androidPerm), REQUEST_CODE_OS_PERMISSION)
                    val status = if (ctx.shouldShowRequestPermissionRationale(androidPerm)) {
                        "denied"
                    } else {
                        "not_determined"
                    }
                    encodeOk(JSONObject().put("status", status))
                } else {
                    encodeError(IronsideOsErrorCode.UNAVAILABLE, "Activity context required to prompt runtime permission")
                }
            }
            else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown permissions op: $op")
        }
    }

    private fun checkPermissionStatus(ctx: Context, perm: String): String {
        if (perm == "files") return "granted"
        if (perm == "biometrics") {
            val avail = probeBiometricAvailability(ctx)
            return if (avail.optBoolean("available", false)) "granted" else "denied"
        }
        if (perm == "notifications" && Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            val nm = ctx.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            return if (nm?.areNotificationsEnabled() != false) "granted" else "denied"
        }
        val androidPerm = mapToAndroidPermission(perm) ?: return "unsupported"
        return if (ctx.checkSelfPermission(androidPerm) == PackageManager.PERMISSION_GRANTED) {
            "granted"
        } else {
            "denied"
        }
    }

    private fun mapToAndroidPermission(perm: String): String? = when (perm) {
        "camera" -> Manifest.permission.CAMERA
        "microphone" -> Manifest.permission.RECORD_AUDIO
        "notifications" ->
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) Manifest.permission.POST_NOTIFICATIONS else null
        "photos" ->
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) Manifest.permission.READ_MEDIA_IMAGES else Manifest.permission.READ_EXTERNAL_STORAGE
        "location_when_in_use" -> Manifest.permission.ACCESS_FINE_LOCATION
        "location_always" ->
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) Manifest.permission.ACCESS_BACKGROUND_LOCATION else Manifest.permission.ACCESS_FINE_LOCATION
        "contacts" -> Manifest.permission.READ_CONTACTS
        "bluetooth" ->
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) Manifest.permission.BLUETOOTH_CONNECT else Manifest.permission.BLUETOOTH
        else -> null
    }

    // --- 3. Biometrics (BiometricManager / BiometricPrompt) ---

    private fun handleBiometrics(ctx: Context, op: String, params: JSONObject): String = when (op) {
        "availability" -> encodeOk(probeBiometricAvailability(ctx))
        "authenticate" -> authenticateBiometrics(ctx, params)
        else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown biometrics op: $op")
    }

    private fun probeBiometricAvailability(ctx: Context): JSONObject {
        val pm = ctx.packageManager
        val hasFinger = pm.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT)
        val hasFace = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && pm.hasSystemFeature(PackageManager.FEATURE_FACE)
        val hasIris = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && pm.hasSystemFeature(PackageManager.FEATURE_IRIS)
        val kind = when {
            listOf(hasFinger, hasFace, hasIris).count { it } > 1 -> "multiple"
            hasFace -> "face"
            hasFinger -> "fingerprint"
            hasIris -> "iris"
            else -> "none"
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            return JSONObject()
                .put("available", hasFinger)
                .put("enrolled", hasFinger)
                .put("kind", kind)
                .put("fallback_available", true)
        }
        val bm = ctx.getSystemService(BiometricManager::class.java)
            ?: return JSONObject()
                .put("available", false)
                .put("enrolled", false)
                .put("kind", "none")
                .put("fallback_available", false)
                .put("reason", "BiometricManager unavailable")
        val status = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            bm.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.BIOMETRIC_WEAK)
        } else {
            @Suppress("DEPRECATION")
            bm.canAuthenticate()
        }
        val fallbackStatus = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            bm.canAuthenticate(BiometricManager.Authenticators.DEVICE_CREDENTIAL)
        } else {
            BiometricManager.BIOMETRIC_SUCCESS
        }
        val available = status == BiometricManager.BIOMETRIC_SUCCESS
        val enrolled = status != BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED && available
        val out = JSONObject()
            .put("available", available)
            .put("enrolled", enrolled)
            .put("kind", if (available) kind else "none")
            .put("fallback_available", fallbackStatus == BiometricManager.BIOMETRIC_SUCCESS)
        if (!available) {
            out.put("reason", "BiometricManager status=$status")
        }
        return out
    }

    private fun authenticateBiometrics(ctx: Context, params: JSONObject): String {
        val reason = params.optString("reason", "").trim()
        if (reason.isEmpty()) {
            return encodeError(IronsideOsErrorCode.INVALID_INPUT, "biometric reason must not be empty")
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
            return encodeError(IronsideOsErrorCode.UNSUPPORTED, "BiometricPrompt requires API 28+")
        }
        if (Looper.myLooper() == Looper.getMainLooper()) {
            return encodeError(IronsideOsErrorCode.UNAVAILABLE, "synchronous BiometricPrompt must be called off the UI thread")
        }
        val allowFallback = params.optBoolean("allow_device_credential_fallback", false)
        val cancelLabel = params.optString("cancel_label", "Cancel").ifEmpty { "Cancel" }
        val builder = BiometricPrompt.Builder(ctx)
            .setTitle(reason)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && allowFallback) {
            builder.setAllowedAuthenticators(
                BiometricManager.Authenticators.BIOMETRIC_STRONG or
                    BiometricManager.Authenticators.BIOMETRIC_WEAK or
                    BiometricManager.Authenticators.DEVICE_CREDENTIAL
            )
        } else {
            builder.setNegativeButton(cancelLabel, ctx.mainExecutor) { _, _ -> }
        }
        val latch = CountDownLatch(1)
        var outcomeJson: String? = null
        val cancelSignal = CancellationSignal()
        val kind = probeBiometricAvailability(ctx).optString("kind", "multiple")
        builder.build().authenticate(
            cancelSignal,
            ctx.mainExecutor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    outcomeJson = encodeOk(
                        JSONObject()
                            .put("authenticated", true)
                            .put("used_kind", if (kind == "none" && allowFallback) "device_credential" else kind)
                    )
                    latch.countDown()
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                    outcomeJson = encodeError(normalizeBiometricErrorCode(errorCode), errString.toString())
                    latch.countDown()
                }

                override fun onAuthenticationFailed() {
                    // System keeps prompt open for retry until error/cancel/success.
                }
            },
        )
        if (!latch.await(60, TimeUnit.SECONDS)) {
            cancelSignal.cancel()
            return encodeError(IronsideOsErrorCode.CANCELLED, "biometric prompt timed out")
        }
        return outcomeJson ?: encodeError(IronsideOsErrorCode.DENIED, "biometric authentication failed")
    }

    // --- 4. Notifications (NotificationManager) ---

    private fun handleNotifications(ctx: Context, op: String, params: JSONObject): String {
        val nm = ctx.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            ?: return encodeError(IronsideOsErrorCode.UNAVAILABLE, "NotificationManager unavailable")
        return when (op) {
            "authorize" -> {
                val status = checkPermissionStatus(ctx, "notifications")
                encodeOk(JSONObject().put("granted", status == "granted").put("status", status))
            }
            "post" -> {
                val title = params.optString("title", "")
                val body = params.optString("body", "")
                if (title.isBlank() && body.isBlank()) {
                    return encodeError(IronsideOsErrorCode.INVALID_INPUT, "empty notification payload")
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
                    nm.getNotificationChannel(NOTIFICATION_CHANNEL_ID) == null
                ) {
                    nm.createNotificationChannel(
                        NotificationChannel(
                            NOTIFICATION_CHANNEL_ID,
                            "Ironside Notifications",
                            NotificationManager.IMPORTANCE_DEFAULT,
                        )
                    )
                }
                val id = params.optString("id", "").ifEmpty { "ironside-${UUID.randomUUID()}" }
                val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    Notification.Builder(ctx, NOTIFICATION_CHANNEL_ID)
                } else {
                    @Suppress("DEPRECATION")
                    Notification.Builder(ctx)
                }
                builder.setContentTitle(title)
                    .setContentText(body)
                    .setAutoCancel(true)
                val subtitle = params.optString("subtitle", "")
                if (subtitle.isNotEmpty()) builder.setSubText(subtitle)
                val icon = ctx.applicationInfo.icon
                if (icon != 0) builder.setSmallIcon(icon)
                nm.notify(id, id.hashCode(), builder.build())
                encodeOk(JSONObject().put("id", id).put("delivered", true))
            }
            "cancel" -> {
                val id = params.optString("id", "").trim()
                if (id.isEmpty()) {
                    return encodeError(IronsideOsErrorCode.INVALID_INPUT, "missing notification id")
                }
                nm.cancel(id, id.hashCode())
                encodeOk(JSONObject().put("cancelled", true))
            }
            "request_push_token" -> {
                val tok = synchronized(deepLinkLock) { fcmPushToken }
                if (tok != null) {
                    encodeOk(JSONObject().put("token", tok).put("provider", "fcm"))
                } else {
                    encodeError(IronsideOsErrorCode.UNAVAILABLE, "FCM push token not registered")
                }
            }
            else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown notifications op: $op")
        }
    }

    // --- 5. Share & Picker (ACTION_SEND / SAF delegate) ---

    private fun handleSharePicker(ctx: Context, op: String, params: JSONObject): String {
        return when (op) {
        "share", "share_text", "share_url" -> {
            val title = params.optString("title", "")
            val text = params.optString("text", "")
            val url = params.optString("url", "")
            val combined = listOf(text, url).filter { it.isNotEmpty() }.joinToString("\n")
            if (combined.isEmpty()) {
                return encodeError(IronsideOsErrorCode.INVALID_INPUT, "empty share payload")
            }
            val sendIntent = Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_TEXT, combined)
                if (title.isNotEmpty()) putExtra(Intent.EXTRA_SUBJECT, title)
            }
            val chooser = Intent.createChooser(sendIntent, title.ifEmpty { "Share" })
            if (ctx !is Activity) {
                chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            try {
                ctx.startActivity(chooser)
                encodeOk(JSONObject().put("completed", true))
            } catch (e: Exception) {
                encodeError(IronsideOsErrorCode.UNAVAILABLE, "share sheet launch failed: ${e.message}")
            }
        }
        "pick_files", "pick_media", "save_file" -> {
            val handler = onLaunchPicker
            if (handler != null) {
                val data = handler(op, params)
                if (data != null) encodeOk(data) else encodeError(IronsideOsErrorCode.CANCELLED, "picker cancelled")
            } else {
                encodeError(IronsideOsErrorCode.UNAVAILABLE, "Activity SAF picker delegate not attached")
            }
        }
        else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown share_picker op: $op")
        }
    }

    // --- 6. DeepLink (ACTION_VIEW + pending queue) ---

    private fun handleDeepLinks(ctx: Context, op: String, params: JSONObject): String {
        return when (op) {
        "consume_pending" -> {
            val arr = JSONArray()
            synchronized(deepLinkLock) {
                for (item in pendingDeepLinks) arr.put(item)
                pendingDeepLinks.clear()
            }
            encodeOk(JSONObject().put("links", arr))
        }
        "open_url" -> {
            val raw = params.optString("url", "").trim()
            if (raw.isEmpty() || !raw.contains(":")) {
                return encodeError(IronsideOsErrorCode.INVALID_INPUT, "invalid url")
            }
            val uri = Uri.parse(raw)
            val scheme = (uri.scheme ?: "").lowercase()
            if (scheme in setOf("javascript", "file", "data", "vbscript")) {
                return encodeError(IronsideOsErrorCode.DENIED, "blocked unsafe scheme: $scheme")
            }
            val intent = Intent(Intent.ACTION_VIEW, uri)
            if (ctx !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            try {
                ctx.startActivity(intent)
                encodeOk(JSONObject().put("opened", true))
            } catch (e: Exception) {
                encodeError(IronsideOsErrorCode.UNAVAILABLE, "no handler for url: ${e.message}")
            }
        }
        "register_scheme" -> {
            val scheme = params.optString("scheme", "").trim()
            if (scheme.isEmpty()) {
                return encodeError(IronsideOsErrorCode.INVALID_INPUT, "missing scheme")
            }
            val probe = Intent(Intent.ACTION_VIEW, Uri.parse("$scheme://"))
            val resolved = ctx.packageManager.queryIntentActivities(probe, 0)
            if (resolved.isNotEmpty()) {
                encodeOk(JSONObject().put("registered", true))
            } else {
                encodeError(IronsideOsErrorCode.UNSUPPORTED, "scheme '$scheme' not declared in AndroidManifest.xml")
            }
        }
        else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown deep_links op: $op")
        }
    }

    // --- 7. Clipboard (ClipboardManager) ---

    private fun handleClipboard(ctx: Context, op: String, params: JSONObject): String {
        val mgr = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
            ?: return encodeError(IronsideOsErrorCode.UNAVAILABLE, "ClipboardManager unavailable")
        return when (op) {
            "read_text" -> {
                val text = readPlainClipboardText(ctx)
                if (text != null) encodeOk(JSONObject().put("found", true).put("text", text))
                else encodeOk(JSONObject().put("found", false))
            }
            "write_text" -> {
                val text = params.optString("text", "")
                mgr.setPrimaryClip(ClipData.newPlainText("ironside", text))
                encodeOk(JSONObject())
            }
            "clear" -> {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    mgr.clearPrimaryClip()
                } else {
                    mgr.setPrimaryClip(ClipData.newPlainText("", ""))
                }
                encodeOk(JSONObject().put("cleared", true))
            }
            "has_image" -> {
                val hasImg = mgr.primaryClipDescription?.hasMimeType("image/*") == true
                encodeOk(JSONObject().put("has_image", hasImg))
            }
            "read" -> when (params.optString("format", "text")) {
                "text" -> {
                    val text = readPlainClipboardText(ctx)
                    if (text != null) encodeOk(JSONObject().put("found", true).put("text", text))
                    else encodeOk(JSONObject().put("found", false))
                }
                "html" -> {
                    val item = mgr.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)
                    val html = item?.htmlText
                    if (html != null) {
                        val out = JSONObject().put("found", true).put("html", html)
                        item.text?.toString()?.let { out.put("alt_text", it) }
                        encodeOk(out)
                    } else {
                        encodeOk(JSONObject().put("found", false))
                    }
                }
                else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "clipboard format unsupported")
            }
            "write" -> when (params.optString("format", "text")) {
                "text" -> {
                    mgr.setPrimaryClip(ClipData.newPlainText("ironside", params.optString("text", "")))
                    encodeOk(JSONObject())
                }
                "html" -> {
                    val html = params.optString("html", "")
                    val alt = params.optString("alt_text", html)
                    mgr.setPrimaryClip(ClipData.newHtmlText("ironside", alt, html))
                    encodeOk(JSONObject())
                }
                else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "clipboard write format unsupported")
            }
            else -> encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown clipboard op: $op")
        }
    }

    // --- 8. DeviceState (BatteryManager / PowerManager / ConnectivityManager) ---

    private fun handleDeviceState(ctx: Context, op: String): String {
        if (op != "sample") {
            return encodeError(IronsideOsErrorCode.UNSUPPORTED, "unknown device_state op: $op")
        }
        return encodeOk(sampleDeviceState(ctx))
    }

    /**
     * Normalizes Android permission / BiometricPrompt / SAF cancellation states across API 29-36
     * (including Android 13+ granular media permissions) into structured cross-platform codes.
     */
    fun normalizePermissionOutcome(granted: Boolean, shouldShowRationale: Boolean): IronsideOsErrorCode {
        return when {
            granted -> IronsideOsErrorCode.INTERNAL
            shouldShowRationale -> IronsideOsErrorCode.DENIED
            else -> IronsideOsErrorCode.PERMANENTLY_DENIED
        }
    }

    fun normalizeBiometricErrorCode(errorCode: Int): IronsideOsErrorCode {
        return when (errorCode) {
            10, 13 -> IronsideOsErrorCode.CANCELLED
            7, 9 -> IronsideOsErrorCode.RESTRICTED
            1, 11, 12, 14 -> IronsideOsErrorCode.UNAVAILABLE
            else -> IronsideOsErrorCode.DENIED
        }
    }

    fun readPlainClipboardText(): String? = readPlainClipboardText(context)

    private fun readPlainClipboardText(ctx: Context): String? {
        val mgr = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return null
        val clip: ClipData = mgr.primaryClip ?: return null
        if (clip.itemCount <= 0) return null
        return clip.getItemAt(0).coerceToText(ctx)?.toString()
    }

    fun sampleDeviceState(): JSONObject = sampleDeviceState(context)

    fun sampleDeviceState(ctx: Context): JSONObject {
        val bm = ctx.getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
        val pm = ctx.getSystemService(Context.POWER_SERVICE) as? PowerManager
        val cm = ctx.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
        val pct = bm?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY) ?: -1
        val batteryIntent = runCatching {
            ctx.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        }.getOrNull()
        val plugged = batteryIntent?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0
        val charging = bm?.isCharging == true || plugged != 0
        val powerSource = when {
            (plugged and BatteryManager.BATTERY_PLUGGED_AC) != 0 -> "ac"
            (plugged and BatteryManager.BATTERY_PLUGGED_USB) != 0 -> "usb"
            charging -> "ac"
            else -> "battery"
        }
        val thermal = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && pm != null) {
            when (pm.currentThermalStatus) {
                PowerManager.THERMAL_STATUS_NONE -> "nominal"
                PowerManager.THERMAL_STATUS_LIGHT, PowerManager.THERMAL_STATUS_MODERATE -> "fair"
                PowerManager.THERMAL_STATUS_SEVERE -> "serious"
                else -> "critical"
            }
        } else {
            "nominal"
        }
        val (network, metered) = probeNetwork(cm)
        val out = JSONObject()
            .put("network", network)
            .put("network_metered", metered)
            .put("charging", charging)
            .put("power_source", powerSource)
            .put("low_power_mode", pm?.isPowerSaveMode == true)
            .put("thermal_state", thermal)
            .put("battery_level", if (pct in 0..100) pct / 100.0 else -1.0)
            .put("os_version", Build.VERSION.RELEASE ?: Build.VERSION.SDK_INT.toString())
        if (pct in 0..100) {
            out.put("battery_level_percent", pct)
        }
        return out
    }

    private fun probeNetwork(cm: ConnectivityManager?): Pair<String, Boolean> {
        if (cm == null) return "unknown" to false
        return try {
            val active = cm.activeNetwork ?: return "offline" to false
            val caps = cm.getNetworkCapabilities(active) ?: return "unknown" to false
            val kind = when {
                caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
                caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cellular"
                caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet"
                else -> "unknown"
            }
            kind to cm.isActiveNetworkMetered
        } catch (_: SecurityException) {
            "unknown" to false
        }
    }

    private fun isValidIdentifier(value: String): Boolean =
        value.isNotEmpty() && value.none { it.isISOControl() }

    private fun encodeOk(data: JSONObject): String =
        JSONObject().put("ok", true).put("data", data).toString()

    private fun encodeError(code: IronsideOsErrorCode, detail: String): String =
        JSONObject().put("ok", false).put("code", code.wireName).put("error", detail).toString()

    companion object {
        private const val ANDROID_KEYSTORE = "AndroidKeyStore"
        private const val KEYSTORE_ALIAS = "ai.yundu.ironside.os.secure_storage.aes256"
        private const val PREFS_SECURE_STORAGE = "ai.yundu.ironside.secure_storage"
        private const val NOTIFICATION_CHANNEL_ID = "ironside_default"
        private const val GCM_IV_LEN = 12
        const val REQUEST_CODE_OS_PERMISSION = 0x4953
    }
}
