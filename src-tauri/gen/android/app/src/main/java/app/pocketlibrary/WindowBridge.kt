package app.pocketlibrary

import android.util.Log

/**
 * The Android half of the surviving-process window repair
 * (tauri-apps/tauri#15671).
 *
 * Tauri 2.12 only creates a window for the activity that started the process.
 * When a foreground service keeps the process alive and the task is swiped, the
 * launcher gives the next activity a fresh id, so no window claims it and the
 * screen stays blank. The Rust shell keeps a one-shot flag set when it refused
 * the exit; this call asks it to rebuild the configured window for the activity
 * that just resumed. Every other resume is a no-op.
 *
 * Delivery is best effort, like [DownloadBridge]: a missing symbol or a cold
 * start before the native library is ready must not take the activity down.
 */
object WindowBridge {
  private const val TAG = "PocketLibraryDownload"

  @JvmStatic
  external fun onActivityResumed()

  fun activityResumed() {
    try {
      onActivityResumed()
    } catch (error: UnsatisfiedLinkError) {
      Log.w(TAG, "the activity resume was not delivered to Rust", error)
    } catch (error: RuntimeException) {
      Log.w(TAG, "the activity resume was not delivered to Rust", error)
    }
  }
}
