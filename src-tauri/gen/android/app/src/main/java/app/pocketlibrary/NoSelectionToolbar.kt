package app.pocketlibrary

import android.content.Context
import android.view.ActionMode
import android.view.Menu
import android.view.MenuInflater
import android.view.View
import android.widget.PopupMenu

/**
 * The `ActionMode` returned instead of Android's text-selection toolbar.
 *
 * Android's WebView starts the Copy / Select all / Share / Web search toolbar by
 * calling `View.startActionMode(callback, TYPE_FLOATING)`, which reaches
 * `DecorView` and then the window callback. Returning a non-null mode from there
 * keeps the selection and Blink's drag handles — returning null makes Chromium
 * call `collapseSelection()` — while nothing is ever drawn, because `DecorView`
 * only builds the floating toolbar when the callback returns null. That is why
 * the app's own highlight/note popover is then the only menu on screen.
 *
 * `getType()` must stay `TYPE_FLOATING`: `DecorView` files a `TYPE_PRIMARY` mode
 * in a different slot and tears down the app's action bar.
 *
 * See `SelectionPopupControllerImpl.showActionModeOrClearOnFailure()` in Chromium
 * and `DecorView.startActionMode` in AOSP; `ActionMode.setType` is public API.
 */
class NoSelectionToolbar(
  private val context: Context,
  anchor: View,
) : ActionMode() {

  // Never reached on the suppression path (`DecorView` skips
  // `onCreateActionMode` when the window callback answers), so it is built only
  // if something asks for the menu.
  private val emptyMenu: Menu by lazy { PopupMenu(context, anchor).menu }

  init {
    // Chromium asked for a floating mode; stay floating.
    setType(ActionMode.TYPE_FLOATING)
  }

  override fun setTitle(title: CharSequence?) {}
  override fun setTitle(resId: Int) {}
  override fun setSubtitle(subtitle: CharSequence?) {}
  override fun setSubtitle(resId: Int) {}
  override fun setCustomView(view: View?) {}
  override fun invalidate() {}
  override fun finish() {}

  override fun getMenu(): Menu = emptyMenu
  override fun getTitle(): CharSequence? = null
  override fun getSubtitle(): CharSequence? = null
  override fun getCustomView(): View? = null
  override fun getMenuInflater(): MenuInflater = MenuInflater(context)
}
