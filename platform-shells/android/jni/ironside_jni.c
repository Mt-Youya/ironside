#include <android/log.h>
#include <android/native_window.h>
#include <android/native_window_jni.h>
#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "IronsideBridge.h"

#define IRONSIDE_LOG_TAG "IronsideJNI"
#define IRONSIDE_LOGE(...) __android_log_print(ANDROID_LOG_ERROR, IRONSIDE_LOG_TAG, __VA_ARGS__)

typedef struct IronsideJniContext {
    IronsideAppHandle *app;
    ANativeWindow *window;
} IronsideJniContext;

typedef struct IronsideJniCallbackCtx {
    JavaVM *vm;
    jobject activity_global;
    jmethodID method_id;
} IronsideJniCallbackCtx;

static IronsideJniContext *ctx_from_handle(jlong handle) {
    if (handle == 0) {
        return NULL;
    }
    return (IronsideJniContext *)(uintptr_t)handle;
}

static int32_t map_android_action_to_phase(jint action_masked) {
    switch (action_masked & 0xff) {
        case 0: /* MotionEvent.ACTION_DOWN */
        case 5: /* MotionEvent.ACTION_POINTER_DOWN */
            return 0;
        case 2: /* MotionEvent.ACTION_MOVE */
            return 1;
        case 1: /* MotionEvent.ACTION_UP */
        case 6: /* MotionEvent.ACTION_POINTER_UP */
            return 2;
        case 3: /* MotionEvent.ACTION_CANCEL */
            return 3;
        default:
            return -1;
    }
}

static void release_native_window(IronsideJniContext *ctx) {
    if (ctx != NULL && ctx->window != NULL) {
        ANativeWindow_release(ctx->window);
        ctx->window = NULL;
    }
}

static JNIEnv *acquire_jni_env(JavaVM *vm, int *did_attach) {
    *did_attach = 0;
    if (vm == NULL) {
        return NULL;
    }
    JNIEnv *env = NULL;
    jint status = (*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6);
    if (status == JNI_OK) {
        return env;
    }
    if (status == JNI_EDETACHED) {
        if ((*vm)->AttachCurrentThread(vm, &env, NULL) == JNI_OK) {
            *did_attach = 1;
            return env;
        }
    }
    return NULL;
}

/*
 * Non-blocking worker-thread wakeup callback.
 * Invokes `IronsideActivity.onKernelRedrawRequested()` which posts onto Android's main Looper.
 * MUST NEVER synchronously wait on the UI thread or re-enter `ironside_app_*`.
 */
static void ironside_jni_on_redraw(void *user_data) {
    IronsideJniCallbackCtx *cb = (IronsideJniCallbackCtx *)user_data;
    if (cb == NULL || cb->vm == NULL || cb->activity_global == NULL || cb->method_id == NULL) {
        return;
    }
    int did_attach = 0;
    JNIEnv *env = acquire_jni_env(cb->vm, &did_attach);
    if (env == NULL) {
        return;
    }
    (*env)->CallVoidMethod(env, cb->activity_global, cb->method_id);
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
    }
    if (did_attach) {
        (*cb->vm)->DetachCurrentThread(cb->vm);
    }
}

static void ironside_jni_on_haptic(int32_t kind_code, void *user_data) {
    IronsideJniCallbackCtx *cb = (IronsideJniCallbackCtx *)user_data;
    if (cb == NULL || cb->vm == NULL || cb->activity_global == NULL || cb->method_id == NULL) {
        return;
    }
    int did_attach = 0;
    JNIEnv *env = acquire_jni_env(cb->vm, &did_attach);
    if (env == NULL) {
        return;
    }
    (*env)->CallVoidMethod(env, cb->activity_global, cb->method_id, (jint)kind_code);
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
    }
    if (did_attach) {
        (*cb->vm)->DetachCurrentThread(cb->vm);
    }
}

/*
 * Exact-once destructor invoked by Rust after `KernelSubscription` drops and all in-flight
 * callbacks return. Deletes the JNI `GlobalRef` and frees the callback context.
 */
static void ironside_jni_release_callback_ctx(void *user_data) {
    IronsideJniCallbackCtx *cb = (IronsideJniCallbackCtx *)user_data;
    if (cb == NULL) {
        return;
    }
    if (cb->vm != NULL && cb->activity_global != NULL) {
        int did_attach = 0;
        JNIEnv *env = acquire_jni_env(cb->vm, &did_attach);
        if (env != NULL) {
            (*env)->DeleteGlobalRef(env, cb->activity_global);
            if (did_attach) {
                (*cb->vm)->DetachCurrentThread(cb->vm);
            }
        }
    }
    free(cb);
}

static IronsideJniCallbackCtx *alloc_activity_callback_ctx(
    JNIEnv *env,
    jobject activity,
    const char *method_name,
    const char *method_sig
) {
    if (env == NULL || activity == NULL) {
        return NULL;
    }
    JavaVM *vm = NULL;
    if ((*env)->GetJavaVM(env, &vm) != JNI_OK || vm == NULL) {
        return NULL;
    }
    jclass cls = (*env)->GetObjectClass(env, activity);
    if (cls == NULL) {
        return NULL;
    }
    jmethodID mid = (*env)->GetMethodID(env, cls, method_name, method_sig);
    (*env)->DeleteLocalRef(env, cls);
    if (mid == NULL) {
        if ((*env)->ExceptionCheck(env)) {
            (*env)->ExceptionClear(env);
        }
        return NULL;
    }
    jobject global_ref = (*env)->NewGlobalRef(env, activity);
    if (global_ref == NULL) {
        return NULL;
    }
    IronsideJniCallbackCtx *cb = (IronsideJniCallbackCtx *)calloc(1, sizeof(*cb));
    if (cb == NULL) {
        (*env)->DeleteGlobalRef(env, global_ref);
        return NULL;
    }
    cb->vm = vm;
    cb->activity_global = global_ref;
    cb->method_id = mid;
    return cb;
}

static jlong wrap_app_handle(IronsideAppHandle *app) {
    if (app == NULL) {
        return 0;
    }
    IronsideJniContext *ctx = (IronsideJniContext *)calloc(1, sizeof(*ctx));
    if (ctx == NULL) {
        ironside_app_destroy(app);
        return 0;
    }
    ctx->app = app;
    ctx->window = NULL;
    return (jlong)(uintptr_t)ctx;
}

JNIEXPORT jlong JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeCreateDefaultRegistered(JNIEnv *env, jobject thiz) {
    (void)env;
    (void)thiz;
    return wrap_app_handle(ironside_app_create_default_registered());
}

JNIEXPORT jlong JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeCreateRegistered(
    JNIEnv *env,
    jobject thiz,
    jstring name
) {
    (void)thiz;
    if (name == NULL) {
        return 0;
    }
    const char *utf8 = (*env)->GetStringUTFChars(env, name, NULL);
    if (utf8 == NULL) {
        return 0;
    }
    size_t len = strlen(utf8);
    IronsideAppHandle *app = ironside_app_create_registered((const uint8_t *)utf8, len);
    (*env)->ReleaseStringUTFChars(env, name, utf8);
    return wrap_app_handle(app);
}

JNIEXPORT jlong JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeCreateTodoKernel(JNIEnv *env, jobject thiz) {
    (void)env;
    (void)thiz;
    IronsideAppHandle *app = ironside_app_create_todo_kernel();
    if (app == NULL) {
        IRONSIDE_LOGE("ironside_app_create_todo_kernel returned NULL");
        return 0;
    }
    return wrap_app_handle(app);
}

JNIEXPORT void JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeRegisterRedrawCallback(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jobject activity
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return;
    }
    IronsideJniCallbackCtx *cb =
        alloc_activity_callback_ctx(env, activity, "onKernelRedrawRequested", "()V");
    if (cb == NULL) {
        IRONSIDE_LOGE("Failed to allocate JNI redraw callback context");
        return;
    }
    if (ironside_app_set_redraw_callback(
            ctx->app,
            ironside_jni_on_redraw,
            cb,
            ironside_jni_release_callback_ctx
        ) != 0) {
        ironside_jni_release_callback_ctx(cb);
    }
}

JNIEXPORT void JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeClearRedrawCallback(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return;
    }
    (void)ironside_app_set_redraw_callback(ctx->app, NULL, NULL, NULL);
}

JNIEXPORT void JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeRegisterHapticCallback(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jobject activity
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return;
    }
    IronsideJniCallbackCtx *cb =
        alloc_activity_callback_ctx(env, activity, "onHapticRequested", "(I)V");
    if (cb == NULL) {
        IRONSIDE_LOGE("Failed to allocate JNI haptic callback context");
        return;
    }
    if (ironside_app_set_haptic_callback(
            ctx->app,
            ironside_jni_on_haptic,
            cb,
            ironside_jni_release_callback_ctx
        ) != 0) {
        ironside_jni_release_callback_ctx(cb);
    }
}

JNIEXPORT void JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeClearHapticCallback(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return;
    }
    (void)ironside_app_set_haptic_callback(ctx->app, NULL, NULL, NULL);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeTriggerHaptic(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jint kind_code
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jint)ironside_app_trigger_haptic(ctx->app, (int32_t)kind_code);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeAttachSurface(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jobject surface,
    jint width,
    jint height,
    jfloat scale
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL || surface == NULL) {
        return -1;
    }
    ANativeWindow *new_window = ANativeWindow_fromSurface(env, surface);
    if (new_window == NULL) {
        IRONSIDE_LOGE("ANativeWindow_fromSurface returned NULL");
        return -1;
    }

    /* Detach any existing GPU surface BEFORE releasing its ANativeWindow*. */
    if (ctx->window != NULL) {
        (void)ironside_app_detach_surface(ctx->app);
        release_native_window(ctx);
    }

    uint32_t pw = width > 0 ? (uint32_t)width : 1u;
    uint32_t ph = height > 0 ? (uint32_t)height : 1u;
    int32_t state = ironside_app_state(ctx->app);
    int32_t rc = (state == 3)
        ? ironside_app_resume_native_surface(ctx->app, (void *)new_window, pw, ph, (float)scale)
        : ironside_app_attach_native_surface(ctx->app, (void *)new_window, pw, ph, (float)scale);

    if (rc == 0) {
        ctx->window = new_window;
    } else {
        ANativeWindow_release(new_window);
        IRONSIDE_LOGE("native surface attach/resume failed with code %d", rc);
    }
    return (jint)rc;
}

JNIEXPORT void JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeResize(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jint width,
    jint height,
    jfloat scale
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return;
    }
    uint32_t pw = width > 0 ? (uint32_t)width : 1u;
    uint32_t ph = height > 0 ? (uint32_t)height : 1u;
    (void)ironside_app_resize(ctx->app, pw, ph, (float)scale);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnTouch(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jint action_masked,
    jfloat x,
    jfloat y
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    int32_t phase = map_android_action_to_phase(action_masked);
    if (phase < 0) {
        return 0;
    }
    return (jint)ironside_app_on_touch(ctx->app, phase, (float)x, (float)y);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnTouchAt(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jint action_masked,
    jfloat x,
    jfloat y,
    jlong timestamp_ms
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    int32_t phase = map_android_action_to_phase(action_masked);
    if (phase < 0) {
        return 0;
    }
    uint64_t ts = timestamp_ms > 0 ? (uint64_t)timestamp_ms : 0u;
    return (jint)ironside_app_on_touch_at(ctx->app, phase, (float)x, (float)y, ts);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnMultiTouch(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jlong pointer_id,
    jint action_masked,
    jfloat x,
    jfloat y,
    jlong timestamp_ms
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    int32_t phase = map_android_action_to_phase(action_masked);
    if (phase < 0) {
        return 0;
    }
    uint64_t pid = pointer_id >= 0 ? (uint64_t)pointer_id : 0u;
    uint64_t ts = timestamp_ms > 0 ? (uint64_t)timestamp_ms : 0u;
    return (jint)ironside_app_on_multi_touch(ctx->app, pid, phase, (float)x, (float)y, ts);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnImePreedit(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jstring text,
    jint cursor_start,
    jint cursor_end
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    if (text == NULL) {
        return (jint)ironside_app_on_ime_preedit(
            ctx->app,
            NULL,
            0,
            (int32_t)cursor_start,
            (int32_t)cursor_end
        );
    }
    const char *utf8 = (*env)->GetStringUTFChars(env, text, NULL);
    if (utf8 == NULL) {
        return -1;
    }
    size_t len = strlen(utf8);
    int32_t rc = ironside_app_on_ime_preedit(
        ctx->app,
        (const uint8_t *)utf8,
        len,
        (int32_t)cursor_start,
        (int32_t)cursor_end
    );
    (*env)->ReleaseStringUTFChars(env, text, utf8);
    return (jint)rc;
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnTextInput(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jstring text
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL || text == NULL) {
        return -1;
    }
    const char *utf8 = (*env)->GetStringUTFChars(env, text, NULL);
    if (utf8 == NULL) {
        return -1;
    }
    size_t len = strlen(utf8);
    int32_t rc = ironside_app_text_input(ctx->app, (const uint8_t *)utf8, len);
    (*env)->ReleaseStringUTFChars(env, text, utf8);
    return (jint)rc;
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnBackspace(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jint)ironside_app_backspace(ctx->app);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnSubmit(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jint)ironside_app_submit(ctx->app);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnKeySpecial(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jint key_code
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jint)ironside_app_on_key_special(ctx->app, (int32_t)key_code);
}

JNIEXPORT jfloatArray JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeImeCaretRect(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return NULL;
    }
    float rect[4] = {0.0f, 0.0f, 0.0f, 0.0f};
    if (ironside_app_ime_caret_rect(ctx->app, &rect[0], &rect[1], &rect[2], &rect[3]) != 1) {
        return NULL;
    }
    jfloatArray out = (*env)->NewFloatArray(env, 4);
    if (out == NULL) {
        return NULL;
    }
    (*env)->SetFloatArrayRegion(env, out, 0, 4, rect);
    return out;
}

JNIEXPORT jstring JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeImeTextContextJson(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jint max_before_chars,
    jint max_after_chars
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return NULL;
    }
    size_t before = max_before_chars > 0 ? (size_t)max_before_chars : 0u;
    size_t after = max_after_chars > 0 ? (size_t)max_after_chars : 0u;
    char *json = ironside_app_ime_text_context_json(ctx->app, before, after);
    if (json == NULL) {
        return NULL;
    }
    jstring result = (*env)->NewStringUTF(env, json);
    ironside_string_free(json);
    return result;
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeSetSafeAreaInsets(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jfloat top,
    jfloat right,
    jfloat bottom,
    jfloat left
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jint)ironside_app_set_safe_area_insets(
        ctx->app,
        (float)top,
        (float)right,
        (float)bottom,
        (float)left
    );
}

JNIEXPORT jfloat JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeSetSoftKeyboardHeight(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jfloat logical_height
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1.0f;
    }
    return (jfloat)ironside_app_set_soft_keyboard_height(ctx->app, (float)logical_height);
}

JNIEXPORT jboolean JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeSoftKeyboardVisible(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return JNI_FALSE;
    }
    return ironside_app_soft_keyboard_visible(ctx->app) == 1 ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeSetSystemColorScheme(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jboolean is_dark
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jint)ironside_app_set_system_color_scheme(ctx->app, is_dark ? 1 : 0);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeAdvanceTime(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jlong now_ms
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    uint64_t ts = now_ms > 0 ? (uint64_t)now_ms : 0u;
    return (jint)ironside_app_advance_time(ctx->app, ts);
}

JNIEXPORT jlong JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeNextDeadlineMs(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jlong)ironside_app_next_deadline_ms(ctx->app);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOrientation(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jint)ironside_app_orientation(ctx->app);
}

JNIEXPORT jfloat JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOverscrollY(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return 0.0f;
    }
    return (jfloat)ironside_app_overscroll_y(ctx->app);
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeSyncAndRender(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    (void)ironside_app_sync_kernel(ctx->app);
    return (jint)ironside_app_render_frame(ctx->app);
}

JNIEXPORT jlong JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeRevision(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return -1;
    }
    return (jlong)ironside_app_revision(ctx->app);
}

JNIEXPORT jstring JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativePendingApprovalsJson(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return NULL;
    }
    char *json = ironside_app_pending_approvals_json(ctx->app);
    if (json == NULL) {
        return NULL;
    }
    jstring result = (*env)->NewStringUTF(env, json);
    ironside_string_free(json);
    return result;
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeDecideApproval(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jlong approval_id,
    jboolean approve,
    jstring reason
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL || approval_id < 0) {
        return -1;
    }
    if (reason == NULL) {
        return (jint)ironside_app_decide_approval(
            ctx->app,
            (uint64_t)approval_id,
            approve ? 1 : 0,
            NULL,
            0
        );
    }
    const char *utf8 = (*env)->GetStringUTFChars(env, reason, NULL);
    if (utf8 == NULL) {
        return -1;
    }
    size_t len = strlen(utf8);
    int32_t rc = ironside_app_decide_approval(
        ctx->app,
        (uint64_t)approval_id,
        approve ? 1 : 0,
        (const uint8_t *)utf8,
        len
    );
    (*env)->ReleaseStringUTFChars(env, reason, utf8);
    return (jint)rc;
}

JNIEXPORT jstring JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeExportA11ySnapshotJson(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return NULL;
    }
    char *json = ironside_app_export_a11y_snapshot_json(ctx->app);
    if (json == NULL) {
        return NULL;
    }
    jstring result = (*env)->NewStringUTF(env, json);
    ironside_string_free(json);
    return result;
}

JNIEXPORT jint JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeDispatchA11yActionJson(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jstring action_json
) {
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL || action_json == NULL) {
        return -1;
    }
    const char *utf8 = (*env)->GetStringUTFChars(env, action_json, NULL);
    if (utf8 == NULL) {
        return -1;
    }
    size_t len = strlen(utf8);
    int32_t rc = ironside_app_dispatch_a11y_action_json(
        ctx->app,
        (const uint8_t *)utf8,
        len
    );
    (*env)->ReleaseStringUTFChars(env, action_json, utf8);
    return (jint)rc;
}

JNIEXPORT void JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeOnBackground(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL || ctx->app == NULL) {
        return;
    }
    /* Drop GPU surface & release EditLeases BEFORE releasing ANativeWindow*. */
    (void)ironside_app_on_background(ctx->app);
    release_native_window(ctx);
}

JNIEXPORT void JNICALL
Java_ai_yundu_ironside_IronsideActivity_nativeDestroy(
    JNIEnv *env,
    jobject thiz,
    jlong handle
) {
    (void)env;
    (void)thiz;
    IronsideJniContext *ctx = ctx_from_handle(handle);
    if (ctx == NULL) {
        return;
    }
    if (ctx->app != NULL) {
        /* Unsubscribes callbacks (invoking release_fn) and drops GPU surface first. */
        ironside_app_destroy(ctx->app);
        ctx->app = NULL;
    }
    release_native_window(ctx);
    free(ctx);
}
