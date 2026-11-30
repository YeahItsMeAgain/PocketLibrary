package app.pocketlibrary

import android.util.Log
import org.json.JSONObject

/**
 * One notification or lifecycle decision the service hands back to Rust.
 *
 * The service never cancels a transfer itself: the queue and the engine live
 * in Rust (ADR 0010), and this object only names what the person was looking at
 * when they acted. `downloadId` is absent when the service had no row.
 */
data class DownloadAction(
  val action: String,
  val downloadId: Long?,
  val detail: String? = null,
) {
  fun toJson(): String {
    val json = JSONObject()
    json.put("action", action)
    downloadId?.let { json.put("downloadId", it) }
    detail?.let { json.put("detail", it) }
    return json.toString()
  }
}

/**
 * The JNI half of the download seam (ADR 0010).
 *
 * The symbol `Java_app_pocketlibrary_DownloadBridge_onAction` is exported by the
 * Rust `download_service` module in the app's native library. Delivery is
 * best-effort, exactly as [AudioBridge] is: a missing symbol must not take the
 * service down with it, so a failure is logged. Whether the service stops is
 * the caller's decision: a swipe and a battery report do not, a pause or cancel
 * does.
 */
object DownloadBridge {
  private const val TAG = "PocketLibraryDownload"

  /** The person paused the transfer from the notification. */
  const val ACTION_PAUSE = "pause"

  /** The person cancelled the transfer from the notification. */
  const val ACTION_CANCEL = "cancel"

  /** Android 15's dataSync quota ran out; the row stops and can resume later. */
  const val ACTION_TIMEOUT = "timeout"

  /** Android refused the notification itself (a background start, a bad type). */
  const val ACTION_REFUSED = "refused"

  /** The task was swiped away; the transfer keeps running on purpose. */
  const val ACTION_TASK_REMOVED = "taskRemoved"

  /** The partial wake lock could not be held, so the CPU may now sleep. */
  const val ACTION_WAKE_LOCK_LOST = "wakeLockLost"

  /** Whether Android lets this app keep its wake lock, once per transfer. */
  const val ACTION_BATTERY = "battery"

  /** The system destroyed the service while its row was still running. */
  const val ACTION_SERVICE_LOST = "serviceLost"

  @JvmStatic
  external fun onAction(actionJson: String)

  fun notify(action: String, downloadId: Long?, detail: String? = null) {
    val payload = DownloadAction(action, downloadId, detail).toJson()
    try {
      onAction(payload)
    } catch (error: UnsatisfiedLinkError) {
      Log.w(TAG, "download action was not delivered to Rust", error)
    } catch (error: RuntimeException) {
      Log.w(TAG, "download action was not delivered to Rust", error)
    }
  }
}
