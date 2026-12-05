package app.pocketlibrary

import android.os.Bundle
import android.view.ActionMode
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  private var webView: WebView? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  override fun onResume() {
    super.onResume()
    // Tauri 2.12 cannot emit a resume for an activity with no window, so the
    // surviving-process case is reported from here; the Rust shell decides
    // whether the configured window is missing (tauri-apps/tauri#15671).
    WindowBridge.activityResumed()
  }

  // WryActivity hands over the one WebView it created, before the page loads.
  // It is only used as the popup anchor for the no-op action mode.
  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
  }

  /**
   * The reader draws its own highlight/note popover, so Android's copy/share
   * toolbar would only sit on top of it. Swap the floating text-selection mode
   * for a no-op one.
   *
   * Returning null is not an option: Chromium treats that as "the menu could not
   * be started" and collapses the selection, which would kill the popover too.
   * A non-null floating mode keeps the selection and the drag handles while
   * `DecorView` skips building the toolbar, so there is no flash.
   *
   * A text field keeps its native menu: `getHitTestResult` is Chromium's own
   * answer for where the long press landed, so the note box and the search field
   * still copy and paste. If the hit test is stale on some device the result is
   * only that the native menu appears, which is the behaviour without this
   * change — never a lost selection.
   */
  override fun onWindowStartingActionMode(
    callback: ActionMode.Callback?,
    type: Int,
  ): ActionMode? {
    if (
      type == ActionMode.TYPE_FLOATING &&
      SelectionMenuControl.suppress &&
      webView?.hitTestResult?.type != WebView.HitTestResult.EDIT_TEXT_TYPE
    ) {
      val anchor = webView
      if (anchor != null) return NoSelectionToolbar(this, anchor)
    }
    return super.onWindowStartingActionMode(callback, type)
  }
}

/**
 * One switch for "the app draws its own selection UI", so a future screen that
 * needs the native copy/share menu can say so without editing the activity.
 */
object SelectionMenuControl {
  @Volatile var suppress: Boolean = true
}
