package app.pocketlibrary

import android.os.Bundle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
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
}
