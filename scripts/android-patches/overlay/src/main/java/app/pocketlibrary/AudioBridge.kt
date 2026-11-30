package app.pocketlibrary

import android.util.Log
import app.tauri.plugin.JSObject
import org.json.JSONObject

/**
 * One report from the native service to Rust, in the camelCase wire shape the
 * shell's `PlaybackState` expects.
 *
 * `positionMs` and `durationMs` are Media3's per-file numbers for the item at
 * `itemIndex`; Rust folds them into the Book's one Position through the
 * narration's timeline. For a single file the two are the same.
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
  val itemIndex: Int = 0,
) {
  fun toJson(): String {
    val json = JSONObject()
    bookId?.let { json.put("bookId", it) }
    json.put("status", status)
    json.put("positionMs", positionMs)
    json.put("durationMs", durationMs)
    json.put("itemIndex", itemIndex)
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
    result.put("itemIndex", itemIndex)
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

  /**
   * The `(file, offset)` for a jump of `deltaMs` from the service's current
   * place, resolved by Rust against the Book's one timeline.
   *
   * Null when no timeline is loaded (or the native library is older): the
   * service then falls back to a jump inside the current file.
   */
  @JvmStatic
  external fun skipTarget(itemIndex: Int, itemPositionMs: Long, deltaMs: Long): LongArray?

  fun skip(itemIndex: Int, itemPositionMs: Long, deltaMs: Long): Pair<Int, Long>? {
    return try {
      skipTarget(itemIndex, itemPositionMs, deltaMs)
        ?.takeIf { it.size == 2 }
        ?.let { it[0].toInt() to it[1] }
    } catch (error: UnsatisfiedLinkError) {
      Log.w(TAG, "the skip target was not resolved natively", error)
      null
    } catch (error: RuntimeException) {
      Log.w(TAG, "the skip target was not resolved natively", error)
      null
    }
  }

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
