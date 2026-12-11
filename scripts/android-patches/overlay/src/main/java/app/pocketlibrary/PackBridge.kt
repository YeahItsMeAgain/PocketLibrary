package app.pocketlibrary

import android.util.Log
import org.json.JSONObject

/**
 * What the pack service or the network callback hands back to Rust.
 *
 * The service never pauses a download itself: pack state lives in the Rust
 * supervisor, and this object only names what the person was looking at
 * when they acted. `bundleId` is absent when the service had no pack.
 */
data class PackAction(
  val action: String,
  val bundleId: String?,
  val detail: String? = null,
) {
  fun toJson(): String {
    val json = JSONObject()
    json.put("action", action)
    bundleId?.let { json.put("bundleId", it) }
    detail?.let { json.put("detail", it) }
    return json.toString()
  }
}

/**
 * The JNI half of the pack seam.
 *
 * The symbols `Java_app_pocketlibrary_PackBridge_onAction` and
 * `Java_app_pocketlibrary_PackBridge_onConnectivity` are exported by the
 * Rust `pack_service` module in the app's native library. Delivery is
 * best-effort, exactly as [DownloadBridge] is: a missing symbol must not
 * take the service or the network callback down with it, so a failure is
 * logged. Whether a transfer stops is the Rust supervisor's decision.
 */
object PackBridge {
  private const val TAG = "PocketLibraryPack"

  /** The person paused the download from the notification. */
  const val ACTION_PAUSE = "pause"

  /** The person cancelled the download from the notification. */
  const val ACTION_CANCEL = "cancel"

  /** Android 15's dataSync quota ran out; the download stops and can resume later. */
  const val ACTION_TIMEOUT = "timeout"

  /** Android refused the notification itself (a background start, a bad type). */
  const val ACTION_REFUSED = "refused"

  /** The task was swiped away; the download keeps running on purpose. */
  const val ACTION_TASK_REMOVED = "taskRemoved"

  /** The partial wake lock could not be held, so the CPU may now sleep. */
  const val ACTION_WAKE_LOCK_LOST = "wakeLockLost"

  /** The system destroyed the service while its pack was still running. */
  const val ACTION_SERVICE_LOST = "serviceLost"

  @JvmStatic
  external fun onAction(actionJson: String)

  /**
   * One connectivity classification: [online] is whether the default
   * network can reach the internet, [metered] whether it is metered
   * (mobile data). Rust turns the pair into its supervisor state.
   */
  @JvmStatic
  external fun onConnectivity(connectivityJson: String)

  fun notify(action: String, bundleId: String?, detail: String? = null) {
    val payload = PackAction(action, bundleId, detail).toJson()
    try {
      onAction(payload)
    } catch (error: UnsatisfiedLinkError) {
      Log.w(TAG, "pack action was not delivered to Rust", error)
    } catch (error: RuntimeException) {
      Log.w(TAG, "pack action was not delivered to Rust", error)
    }
  }

  fun notifyConnectivity(online: Boolean, metered: Boolean) {
    val json = JSONObject()
    json.put("online", online)
    json.put("metered", metered)
    try {
      onConnectivity(json.toString())
    } catch (error: UnsatisfiedLinkError) {
      Log.w(TAG, "connectivity change was not delivered to Rust", error)
    } catch (error: RuntimeException) {
      Log.w(TAG, "connectivity change was not delivered to Rust", error)
    }
  }
}
