package ai.yundu.ironside

import ai.yundu.ironside.generated.IronsideControlPlane
import android.app.DatePickerDialog
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Outline
import android.graphics.drawable.GradientDrawable
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.text.method.PasswordTransformationMethod
import android.view.Gravity
import android.view.View
import android.view.ViewOutlineProvider
import android.view.inputmethod.EditorInfo
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.Spinner
import android.widget.Switch
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Dual-mode Android Native View Island host & 6-control `.native()` binding coordinator
 * (ADR-0011 / ADR-0035 §3 / ADR-0041).
 *
 * Manages real Android native views (`EditText` text/password/number/multiline, `DatePickerDialog`
 * trigger `Button`, `Spinner`, and `Switch`) with layout/clip/occlusion sync, `sync_revision`
 * echo suppression, and reverse control-plane event dispatch while blocking WebView factory names.
 */
enum class IslandCompositionMode(val wireName: String) {
    OVERLAY_HOST("overlay_host"),
    TEXTURE_BACKED("texture_backed"),
}

fun interface NativeIslandFactory {
    fun createView(context: Context, id: Long, kind: String, mode: IslandCompositionMode): View
}

private class HostedNativeControl(
    val id: Long,
    val kindTag: String,
    val view: View,
) {
    var lastEmittedRevision: Long = 0L
    var programmaticUpdate: Boolean = false
    var minVal: Double = 0.0
    var maxVal: Double = 100.0
    var precision: Int = 0
    var year: Int = 2026
    var month: Int = 1
    var day: Int = 1
    var optionValues: List<String> = emptyList()
    var optionLabels: List<String> = emptyList()
}

class IronsideNativeIslandHost(
    private val container: FrameLayout,
    private val onFocusChanged: (Long, Boolean) -> Unit = { _, _ -> },
    private val onDidDispatchControlEvent: () -> Unit = {},
) {
    private val factories = mutableMapOf<String, NativeIslandFactory>()
    private val liveViews = mutableMapOf<Long, View>()
    private val externalTextures = mutableMapOf<Long, Long>()
    private val occludedIds = mutableSetOf<Long>()
    private val hostedControls = mutableMapOf<Long, HostedNativeControl>()
    private var focusedId: Long? = null
    private var appHandle: Long = 0L

    /** Optional hook invoked when a native control emits a JSON event (also used by Debug Preview). */
    var onControlEventJson: ((String) -> Unit)? = null

    fun attachHandle(handle: Long) {
        appHandle = handle
    }

    fun hasFocusedControl(): Boolean = focusedId != null

    fun hasVisibleControls(): Boolean = hostedControls.values.any { it.view.visibility == View.VISIBLE }

    fun attachExternalTexture(id: Long, textureHandleId: Long) {
        externalTextures[id] = textureHandleId
    }

    fun registerFactory(kind: String, factory: NativeIslandFactory): Boolean {
        val lower = kind.trim().lowercase()
        if (lower.isEmpty() || lower.contains("webview") || lower.contains("web_view")) {
            return false
        }
        factories[kind] = factory
        return true
    }

    fun mount(
        id: Long,
        kind: String,
        mode: IslandCompositionMode,
        xPx: Float,
        yPx: Float,
        widthPx: Float,
        heightPx: Float,
        cornerRadiusPx: Float,
    ): Boolean {
        val factory = factories[kind] ?: return false
        unmount(id)
        val view = factory.createView(container.context, id, kind, mode)
        applyGeometry(view, xPx, yPx, widthPx, heightPx, cornerRadiusPx)
        view.visibility = if (mode == IslandCompositionMode.TEXTURE_BACKED || occludedIds.contains(id)) {
            View.GONE
        } else {
            View.VISIBLE
        }
        container.addView(view)
        liveViews[id] = view
        return true
    }

    /** Reconciles all 6 `.native()` controls exported by the Rust engine for `handle`. */
    fun syncFromEngine(handle: Long = appHandle) {
        if (handle == 0L) return
        appHandle = handle
        val raw = IronsideControlPlane.exportNativeControlsJson(handle) ?: return
        val arr = try {
            JSONArray(raw)
        } catch (_: Exception) {
            return
        }
        syncFromJsonArray(arr) { _, _ -> true }
    }

    /** Reconciles native controls from a parsed JSON array (used by both engine and Debug Preview). */
    fun syncFromJsonArray(
        snapshots: JSONArray,
        shouldApply: (widgetId: Long, syncRevision: Long) -> Boolean,
    ) {
        val liveIds = HashSet<Long>(snapshots.length())
        for (i in 0 until snapshots.length()) {
            val snap = snapshots.optJSONObject(i) ?: continue
            val id = snap.optLong("id", 0L)
            liveIds.add(id)
            val descriptor = snap.optJSONObject("descriptor") ?: continue
            val rev = descriptor.optLong("sync_revision", 0L)
            if (shouldApply(id, rev)) {
                reconcileControlSnapshot(id, snap, descriptor)
            }
        }
        for (existingId in hostedControls.keys.toList()) {
            if (!liveIds.contains(existingId)) {
                removeControl(existingId)
            }
        }
    }

    private fun reconcileControlSnapshot(id: Long, snap: JSONObject, descriptor: JSONObject) {
        val kindObj = descriptor.optJSONObject("kind") ?: return
        val kindTag = kindObj.optString("kind", "")
        if (kindTag.isEmpty()) return

        val existing = hostedControls[id]
        if (existing != null && existing.kindTag != kindTag) {
            removeControl(id)
        }
        val entry = hostedControls[id] ?: createControlEntry(id, kindTag).also { created ->
            container.addView(created.view)
            hostedControls[id] = created
            liveViews[id] = created.view
        }

        val density = container.resources.displayMetrics.density.coerceAtLeast(1.0f)
        val x = snap.optDouble("x", 0.0).toFloat()
        val y = snap.optDouble("y", 0.0).toFloat()
        val w = snap.optDouble("width", 1.0).toFloat().coerceAtLeast(1.0f)
        val h = snap.optDouble("height", 1.0).toFloat().coerceAtLeast(1.0f)
        val cornerRadius = descriptor.optDouble("corner_radius", 8.0).toFloat().coerceAtLeast(0.0f)
        applyGeometry(entry.view, x * density, y * density, w * density, h * density, cornerRadius * density)

        var visible = snap.optBoolean("visible", true) && !occludedIds.contains(id)
        if (visible && !snap.isNull("clip_x") && !snap.isNull("clip_y") &&
            !snap.isNull("clip_width") && !snap.isNull("clip_height")
        ) {
            val cx = snap.optDouble("clip_x", 0.0).toFloat()
            val cy = snap.optDouble("clip_y", 0.0).toFloat()
            val cw = snap.optDouble("clip_width", 0.0).toFloat()
            val ch = snap.optDouble("clip_height", 0.0).toFloat()
            val ix0 = max(x, cx)
            val iy0 = max(y, cy)
            val ix1 = min(x + w, cx + cw)
            val iy1 = min(y + h, cy + ch)
            if (ix1 - ix0 < 1.0f || iy1 - iy0 < 1.0f) {
                visible = false
            }
        }

        if (!visible && entry.view.hasFocus()) {
            blur(id)
        }
        entry.view.visibility = if (visible) View.VISIBLE else View.GONE
        applyControlDescriptor(entry, descriptor, kindObj, density)
    }

    @Suppress("UseSwitchCompatOrMaterialCode")
    private fun createControlEntry(id: Long, kindTag: String): HostedNativeControl {
        val ctx = container.context
        val view: View = when (kindTag) {
            "text_input", "number_input" -> EditText(ctx).apply {
                isSingleLine = true
                textSize = 15f
                setPadding(24, 10, 24, 10)
            }
            "text_area" -> EditText(ctx).apply {
                isSingleLine = false
                gravity = Gravity.TOP or Gravity.START
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
                textSize = 15f
                setPadding(24, 16, 24, 16)
            }
            "date_picker" -> Button(ctx).apply {
                isAllCaps = false
                textSize = 14f
            }
            "select" -> Spinner(ctx)
            "switch" -> Switch(ctx)
            else -> View(ctx)
        }

        val entry = HostedNativeControl(id, kindTag, view)
        bindControlListeners(entry)
        return entry
    }

    private fun bindControlListeners(entry: HostedNativeControl) {
        val id = entry.id
        entry.view.setOnFocusChangeListener { _, hasFocus ->
            if (hasFocus) {
                focusedId = id
                onFocusChanged(id, true)
                dispatchControlEvent(JSONObject().put("event", "focused").put("widget_id", id))
            } else {
                if (focusedId == id) {
                    focusedId = null
                    onFocusChanged(id, false)
                }
                dispatchControlEvent(JSONObject().put("event", "blurred").put("widget_id", id))
            }
        }

        when (val v = entry.view) {
            is EditText -> {
                v.addTextChangedListener(object : TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                    override fun afterTextChanged(s: Editable?) {
                        if (entry.programmaticUpdate) return
                        entry.lastEmittedRevision += 1L
                        val txt = s?.toString() ?: ""
                        if (entry.kindTag == "number_input") {
                            val parsed = txt.toDoubleOrNull() ?: return
                            val clamped = parsed.coerceIn(entry.minVal, entry.maxVal)
                            dispatchControlEvent(
                                JSONObject()
                                    .put("event", "number_changed")
                                    .put("widget_id", id)
                                    .put("value", clamped)
                                    .put("revision", entry.lastEmittedRevision)
                            )
                        } else {
                            dispatchControlEvent(
                                JSONObject()
                                    .put("event", "text_changed")
                                    .put("widget_id", id)
                                    .put("value", txt)
                                    .put("revision", entry.lastEmittedRevision)
                            )
                        }
                    }
                })
                v.setOnEditorActionListener { _, _, _ ->
                    dispatchControlEvent(
                        JSONObject()
                            .put("event", "submitted")
                            .put("widget_id", id)
                            .put("value", v.text?.toString() ?: "")
                    )
                    v.clearFocus()
                    true
                }
            }
            is Button -> if (entry.kindTag == "date_picker") {
                v.setOnClickListener {
                    DatePickerDialog(
                        container.context,
                        { _, selectedYear, zeroBasedMonth, selectedDay ->
                            val month1 = zeroBasedMonth + 1
                            entry.year = selectedYear
                            entry.month = month1
                            entry.day = selectedDay
                            v.text = String.format(Locale.US, "%04d-%02d-%02d", selectedYear, month1, selectedDay)
                            entry.lastEmittedRevision += 1L
                            dispatchControlEvent(
                                JSONObject()
                                    .put("event", "date_changed")
                                    .put("widget_id", id)
                                    .put("year", selectedYear)
                                    .put("month", month1)
                                    .put("day", selectedDay)
                                    .put("revision", entry.lastEmittedRevision)
                            )
                        },
                        entry.year,
                        (entry.month - 1).coerceIn(0, 11),
                        entry.day.coerceIn(1, 31),
                    ).show()
                }
            }
            is Spinner -> {
                v.onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                    override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, rowId: Long) {
                        if (entry.programmaticUpdate) return
                        val value = entry.optionValues.getOrNull(position) ?: return
                        entry.lastEmittedRevision += 1L
                        dispatchControlEvent(
                            JSONObject()
                                .put("event", "selection_changed")
                                .put("widget_id", id)
                                .put("value", value)
                                .put("revision", entry.lastEmittedRevision)
                        )
                    }

                    override fun onNothingSelected(parent: AdapterView<*>?) {}
                }
            }
            is Switch -> {
                v.setOnCheckedChangeListener { _, isChecked ->
                    if (entry.programmaticUpdate) return@setOnCheckedChangeListener
                    entry.lastEmittedRevision += 1L
                    dispatchControlEvent(
                        JSONObject()
                            .put("event", "switch_toggled")
                            .put("widget_id", id)
                            .put("checked", isChecked)
                            .put("revision", entry.lastEmittedRevision)
                    )
                }
            }
        }
    }

    private fun applyControlDescriptor(
        entry: HostedNativeControl,
        descriptor: JSONObject,
        kind: JSONObject,
        density: Float,
    ) {
        val isDark = descriptor.optBoolean("is_dark", false)
        val disabled = kind.optBoolean("disabled", false)
        val syncRev = descriptor.optLong("sync_revision", 0L)
        val skipEcho = entry.view.hasFocus() && syncRev <= entry.lastEmittedRevision
        val radiusPx = descriptor.optDouble("corner_radius", 10.0).toFloat().coerceAtLeast(4f) * density
        val accentInt = descriptor.optJSONObject("accent_color")?.let {
            Color.argb(it.optInt("a", 255), it.optInt("r", 38), it.optInt("g", 99), it.optInt("b", 235))
        }

        entry.view.isEnabled = !disabled
        when (val v = entry.view) {
            is EditText -> {
                val bg = GradientDrawable().apply {
                    cornerRadius = radiusPx
                    setColor(if (isDark) 0xF0282C34.toInt() else 0xF5FFFFFF.toInt())
                    setStroke((1.0f * density).roundToInt().coerceAtLeast(1), if (isDark) 0xFF454B57.toInt() else 0xFFD0D7DE.toInt())
                }
                v.background = bg
                v.setTextColor(if (isDark) Color.WHITE else 0xFF14181F.toInt())
                v.setHintTextColor(if (isDark) 0xFF9BA3B0.toInt() else 0xFF6E7781.toInt())
                if (entry.kindTag == "number_input") {
                    entry.minVal = kind.optDouble("min", 0.0)
                    entry.maxVal = kind.optDouble("max", 100.0)
                    entry.precision = kind.optInt("precision", 0).coerceAtLeast(0)
                    v.inputType = if (entry.precision > 0) {
                        InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
                    } else {
                        InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED
                    }
                    v.transformationMethod = null
                    if (!skipEcho && kind.has("value") && !kind.isNull("value")) {
                        val formatted = String.format(Locale.US, "%.${entry.precision}f", kind.optDouble("value", 0.0))
                        if (v.text?.toString() != formatted) {
                            entry.programmaticUpdate = true
                            v.setText(formatted)
                            v.setSelection(formatted.length)
                            entry.programmaticUpdate = false
                        }
                    }
                } else {
                    v.hint = kind.optString("placeholder", "")
                    if (entry.kindTag == "text_input") {
                        configureEditTextKeyboard(v, kind.optString("keyboard", "default"), kind.optString("return_key", "default"))
                    }
                    if (!skipEcho && kind.has("value") && !kind.isNull("value")) {
                        val desired = kind.optString("value", "")
                        if (v.text?.toString() != desired) {
                            entry.programmaticUpdate = true
                            v.setText(desired)
                            v.setSelection(desired.length)
                            entry.programmaticUpdate = false
                        }
                    }
                }
            }
            is Button -> if (entry.kindTag == "date_picker") {
                entry.year = kind.optInt("year", entry.year)
                entry.month = kind.optInt("month", entry.month).coerceIn(1, 12)
                entry.day = kind.optInt("day", entry.day).coerceIn(1, 31)
                v.text = String.format(Locale.US, "%04d-%02d-%02d", entry.year, entry.month, entry.day)
                v.setTextColor(if (isDark) Color.WHITE else 0xFF14181F.toInt())
                val bg = GradientDrawable().apply {
                    cornerRadius = radiusPx
                    setColor(if (isDark) 0xFF282C34.toInt() else 0xFFF0F3F7.toInt())
                }
                v.background = bg
            }
            is Spinner -> {
                val opts = kind.optJSONArray("options")
                val values = ArrayList<String>()
                val labels = ArrayList<String>()
                if (opts != null) {
                    for (i in 0 until opts.length()) {
                        val o = opts.optJSONObject(i) ?: continue
                        values.add(o.optString("value", ""))
                        labels.add(o.optString("label", ""))
                    }
                }
                val selectedValue = kind.optString("selected_value", "")
                if (values != entry.optionValues || labels != entry.optionLabels) {
                    entry.optionValues = values
                    entry.optionLabels = labels
                    val adapter = ArrayAdapter(container.context, android.R.layout.simple_spinner_item, labels)
                    adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item)
                    entry.programmaticUpdate = true
                    v.adapter = adapter
                    entry.programmaticUpdate = false
                }
                val idx = entry.optionValues.indexOf(selectedValue)
                if (idx >= 0 && v.selectedItemPosition != idx) {
                    entry.programmaticUpdate = true
                    v.setSelection(idx, false)
                    entry.programmaticUpdate = false
                }
            }
            is Switch -> {
                if (accentInt != null) {
                    v.thumbTintList = ColorStateList.valueOf(accentInt)
                }
                val checked = kind.optBoolean("checked", false)
                if (v.isChecked != checked) {
                    entry.programmaticUpdate = true
                    v.isChecked = checked
                    entry.programmaticUpdate = false
                }
            }
        }
    }

    private fun configureEditTextKeyboard(edit: EditText, keyboard: String, returnKey: String) {
        val (inputType, isPassword) = when (keyboard) {
            "email" -> (InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS) to false
            "url" -> (InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI) to false
            "number" -> InputType.TYPE_CLASS_NUMBER to false
            "decimal" -> (InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL) to false
            "phone" -> InputType.TYPE_CLASS_PHONE to false
            "password" -> (InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD) to true
            else -> InputType.TYPE_CLASS_TEXT to false
        }
        if (edit.inputType != inputType) {
            edit.inputType = inputType
        }
        edit.transformationMethod = if (isPassword) PasswordTransformationMethod.getInstance() else null
        edit.imeOptions = when (returnKey) {
            "done" -> EditorInfo.IME_ACTION_DONE
            "go" -> EditorInfo.IME_ACTION_GO
            "next" -> EditorInfo.IME_ACTION_NEXT
            "search" -> EditorInfo.IME_ACTION_SEARCH
            "send" -> EditorInfo.IME_ACTION_SEND
            else -> EditorInfo.IME_ACTION_UNSPECIFIED
        } or EditorInfo.IME_FLAG_NO_EXTRACT_UI
    }

    private fun dispatchControlEvent(payload: JSONObject) {
        val json = payload.toString()
        onControlEventJson?.invoke(json)
        if (appHandle != 0L) {
            IronsideControlPlane.dispatchNativeControlEventJson(appHandle, json)
            onDidDispatchControlEvent()
        }
    }

    private fun removeControl(id: Long) {
        hostedControls.remove(id)
        unmount(id)
    }

    fun updateGeometry(
        id: Long,
        xPx: Float,
        yPx: Float,
        widthPx: Float,
        heightPx: Float,
        cornerRadiusPx: Float,
    ) {
        val view = liveViews[id] ?: return
        applyGeometry(view, xPx, yPx, widthPx, heightPx, cornerRadiusPx)
    }

    fun setOccluded(id: Long, occluded: Boolean) {
        if (occluded) {
            occludedIds.add(id)
            if (focusedId == id) blur(id)
        } else {
            occludedIds.remove(id)
        }
        liveViews[id]?.visibility = if (occluded) View.GONE else View.VISIBLE
    }

    fun focus(id: Long) {
        val prev = focusedId
        if (prev != null && prev != id) blur(prev)
        val view = liveViews[id] ?: return
        if (view.visibility != View.VISIBLE) return
        focusedId = id
        view.requestFocus()
        onFocusChanged(id, true)
    }

    fun blur(id: Long) {
        val view = liveViews[id] ?: return
        view.clearFocus()
        if (focusedId == id) focusedId = null
        onFocusChanged(id, false)
    }

    fun onGpuSurfaceTouch() {
        focusedId?.let { blur(it) }
    }

    fun suspendBackground() {
        onGpuSurfaceTouch()
        for (view in liveViews.values) {
            view.visibility = View.GONE
        }
    }

    fun unmount(id: Long) {
        if (focusedId == id) blur(id)
        occludedIds.remove(id)
        externalTextures.remove(id)
        hostedControls.remove(id)
        liveViews.remove(id)?.let { container.removeView(it) }
    }

    fun unmountAll() {
        for (id in liveViews.keys.toList()) {
            unmount(id)
        }
        hostedControls.clear()
    }

    private fun applyGeometry(
        view: View,
        xPx: Float,
        yPx: Float,
        widthPx: Float,
        heightPx: Float,
        cornerRadiusPx: Float,
    ) {
        val params = FrameLayout.LayoutParams(
            widthPx.roundToInt().coerceAtLeast(1),
            heightPx.roundToInt().coerceAtLeast(1),
        )
        params.leftMargin = xPx.roundToInt()
        params.topMargin = yPx.roundToInt()
        view.layoutParams = params
        if (cornerRadiusPx > 0f) {
            view.clipToOutline = true
            view.outlineProvider = object : ViewOutlineProvider() {
                override fun getOutline(v: View, outline: Outline) {
                    outline.setRoundRect(0, 0, v.width, v.height, cornerRadiusPx)
                }
            }
        } else {
            view.clipToOutline = false
        }
    }
}
