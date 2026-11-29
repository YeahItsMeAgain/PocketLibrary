package app.pocketlibrary

import android.util.Log
import app.tauri.plugin.JSObject
import org.json.JSONObject

/**
 * One report from the native service to Rust, in the camelCase wire shape the
 * shell's `PlaybackState` expects.
 *
 * `positionMs` is the listener's place in the narration, not the page's. The
 * service writes it; Rust mirrors it and the UI subscribes.
 */
data class PlaybackSnapshot(
  val bookId: Long?,
  val status: String,
  val positionMs: Long,
  val durationMs: Long,
  val error: String?,
  val speed: Double = 1.0,
  val sleepTimerMinutes: Long? = null,
  val sleepTimerRemainingMs: Long? = null,
) {
  fun toJson(): String {
    val json = JSONObject()
    bookId?.let { json.put("bookId", it) }
    json.put("status", status)
    json.put("positionMs", positionMs)
    json.put("durationMs", durationMs)
    error?.let { json.put("error", it) }
    json.put("speed", speed)
    sleepTimerMinutes?.let { json.put("sleepTimerMinutes", it) }
    sleepTimerRemainingMs?.let { json.put("sleepTimerRemainingMs", it) }
    return json.toString()
  }

  fun toJSObject(): JSObject {
    val result = JSObject()
    bookId?.let { result.put("bookId", it) }
    result.put("status", status)
    result.put("positionMs", positionMs)
    result.put("durationMs", durationMs)
    error?.let { result.put("error", it) }
    result.put("speed", speed)
    sleepTimerMinutes?.let { result.put("sleepTimerMinutes", it) }
    sleepTimerRemainingMs?.let { result.put("sleepTimerRemainingMs", it) }
    return result
  }

  companion object {
    fun idle(): PlaybackSnapshot = PlaybackSnapshot(null, "idle", 0, 0, null)
  }
}

/**
 * The JNI half of the playback seam (ADR 0008).
 *
 * The symbol `Java_app_pocketlibrary_AudioBridge_onPlayback` is exported by the
 * Rust `audio` module in the app's native library. Delivery is best-effort: a
 * missing symbol must not take the media service down with it, so a failure is
 * logged and the next tick tries again.
 */
object AudioBridge {
  private const val TAG = "PocketLibraryAudio"

  @JvmStatic
  external fun onPlayback(stateJson: String)

  fun publish(snapshot: PlaybackSnapshot) {
    try {
      onPlayback(snapshot.toJson())
    } catch (error: UnsatisfiedLinkError) {
      Log.w(TAG, "playback state was not delivered to Rust", error)
    } catch (error: RuntimeException) {
      Log.w(TAG, "playback state was not delivered to Rust", error)
    }
  }
}
