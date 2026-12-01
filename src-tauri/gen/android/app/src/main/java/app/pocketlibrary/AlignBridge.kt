package app.pocketlibrary

import android.util.Log
import org.json.JSONObject

/**
 * One notification or lifecycle decision the alignment service hands to Rust.
 *
 * The service never pauses the queue itself: the queue, the order and the
 * artifact live in Rust (ADR 0012), and this object only names what happened.
 */
data class AlignAction(
  val action: String,
  val detail: String? = null,
) {
  fun toJson(): String {
    val json = JSONObject()
    json.put("action", action)
    detail?.let { json.put("detail", it) }
    return json.toString()
  }
}

/**
 * The JNI half of the alignment foreground-service seam (ADR 0012).
 *
 * The symbol `Java_app_pocketlibrary_AlignBridge_onAction` is exported by the
 * Rust `align_foreground` module in the app's native library. Delivery is
 * best-effort, exactly as [DownloadBridge] is: a missing symbol must not take
 * the service down with it, so a failure is logged. Whether the queue pauses
 * is the caller's decision; a swipe, a lost lock and a lost service never do.
 */
object AlignBridge {
  private const val TAG = "PocketLibraryAlign"

  /** The person stopped alignment from the notification. */
  const val ACTION_PAUSE = "pause"

  /** Android's foreground-service allowance ran out; the queue pauses. */
  const val ACTION_TIMEOUT = "timeout"

  /** Android refused the notification itself (a background start, a bad type). */
  const val ACTION_REFUSED = "refused"

  /** The task was swiped away; alignment keeps running on purpose. */
  const val ACTION_TASK_REMOVED = "taskRemoved"

  /** The partial wake lock could not be held, so the CPU may now sleep. */
  const val ACTION_WAKE_LOCK_LOST = "wakeLockLost"

  /** The system destroyed the service while work was still queued. */
  const val ACTION_SERVICE_LOST = "serviceLost"

  @JvmStatic
  external fun onAction(actionJson: String)

  fun notify(action: String, detail: String? = null) {
    val payload = AlignAction(action, detail).toJson()
    try {
      onAction(payload)
    } catch (error: UnsatisfiedLinkError) {
      Log.w(TAG, "align action was not delivered to Rust", error)
    } catch (error: RuntimeException) {
      Log.w(TAG, "align action was not delivered to Rust", error)
    }
  }
}
