package app.pocketlibrary

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.media.ExifInterface
import android.os.Build
import android.util.Base64
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import kotlin.concurrent.thread
import kotlin.math.max
import kotlin.math.roundToInt

@InvokeArg
class DecodePictureArgs {
  var dataBase64: String = ""
  var maxEdge: Int = 640
}

/**
 * Decodes a reader-chosen photo with the platform image decoders and answers
 * a bounded JPEG data URL.
 *
 * The Edit picture page tries the WebView's decoders first, but a WebView
 * `<img>` refuses HEIC/HEIF files on many builds — the gallery default on
 * plenty of phones — so the chosen bytes arrive here as the last resort.
 * `BitmapFactory` takes the sampled-decode path for the formats it knows;
 * `ImageDecoder` is the fallback for what it refuses (HEIC included), and
 * EXIF orientation is applied to whichever bitmap comes back.
 */
@TauriPlugin
class PicturePlugin(activity: Activity) : Plugin(activity) {
  @Command
  fun decodePicture(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(DecodePictureArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("That picture could not be read.", "unreadablePicture")
      return
    }

    // A full-size photo decodes on a worker, never on the UI thread; the
    // answer is one bounded JPEG either way. Throwable, not just Exception:
    // an OutOfMemoryError from a huge decode must reject and settle the
    // invoke, never escape the thread as a crash or a hang.
    thread {
      try {
        val dataUrl = decodeToJpegDataUrl(args.dataBase64, args.maxEdge.coerceIn(1, 4096))
        val result = JSObject()
        result.put("dataUrl", dataUrl)
        invoke.resolve(result)
      } catch (error: Throwable) {
        invoke.reject(
          error.message ?: "That picture could not be read.",
          "unreadablePicture",
        )
      }
    }
  }

  private fun decodeToJpegDataUrl(dataBase64: String, maxEdge: Int): String {
    val bytes = Base64.decode(dataBase64, Base64.NO_WRAP)

    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    val sample = sampleSize(bounds.outWidth, bounds.outHeight, maxEdge)

    // ImageDecoder applies EXIF orientation itself; BitmapFactory does not,
    // so only the sampled path gets the manual turn below.
    var decoderOriented = false
    var decoded: Bitmap? = null
    if (bounds.outWidth > 0 && bounds.outHeight > 0) {
      val sampled = BitmapFactory.Options().apply { inSampleSize = sample }
      decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, sampled)
    }
    if (decoded == null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      val source = ImageDecoder.createSource(ByteBuffer.wrap(bytes))
      decoded = ImageDecoder.decodeBitmap(
        source,
        ImageDecoder.OnHeaderDecodedListener { decoder, info, _ ->
          decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
          // Sample from the decoder's own header size, never the bounds
          // probe above: the formats this path exists for (HEIC/AVIF on
          // builds where BitmapFactory cannot even bound the file) would
          // otherwise decode at full resolution — a 48MP photo is ~192MB
          // of ARGB and dies where it stands.
          val headerSample = sampleSize(info.size.width, info.size.height, maxEdge)
          decoder.setTargetSampleSize(headerSample)
        },
      )
      decoderOriented = true
    }
    val bitmap = decoded ?: throw IllegalArgumentException("That picture could not be read.")

    val oriented = if (decoderOriented) {
      bitmap
    } else {
      applyExifOrientation(bitmap, bytes)
    }
    val scaled = scaleToEdge(oriented, maxEdge)
    if (scaled !== oriented) {
      oriented.recycle()
    }

    val out = ByteArrayOutputStream()
    val encoded = scaled.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, out)
    scaled.recycle()
    if (!encoded) {
      throw IllegalArgumentException("That picture could not be read.")
    }
    return DATA_URL_PREFIX + Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)
  }

  /** The largest power-of-two sample that keeps both edges at or above `maxEdge`. */
  private fun sampleSize(width: Int, height: Int, maxEdge: Int): Int {
    if (width <= 0 || height <= 0 || maxEdge <= 0) return 1
    var sample = 1
    while (width / (sample * 2) >= maxEdge || height / (sample * 2) >= maxEdge) {
      sample *= 2
    }
    return sample
  }

  /** Turn a BitmapFactory bitmap the way its EXIF orientation says. */
  private fun applyExifOrientation(bitmap: Bitmap, bytes: ByteArray): Bitmap {
    val orientation = try {
      ExifInterface(ByteArrayInputStream(bytes))
        .getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
    } catch (error: Exception) {
      return bitmap
    }
    val matrix = Matrix()
    when (orientation) {
      ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
      ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
      ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
      ExifInterface.ORIENTATION_TRANSPOSE -> {
        matrix.postRotate(90f)
        matrix.postScale(-1f, 1f)
      }
      ExifInterface.ORIENTATION_TRANSVERSE -> {
        matrix.postRotate(270f)
        matrix.postScale(-1f, 1f)
      }
      ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
      ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
      else -> return bitmap
    }
    val turned = Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true)
    if (turned !== bitmap) {
      bitmap.recycle()
    }
    return turned
  }

  /** Shrink so the longest edge is at most `maxEdge`; never upscale. */
  private fun scaleToEdge(bitmap: Bitmap, maxEdge: Int): Bitmap {
    val longest = max(bitmap.width, bitmap.height)
    if (longest <= maxEdge) return bitmap
    val scale = maxEdge.toFloat() / longest.toFloat()
    val width = max(1, (bitmap.width * scale).roundToInt())
    val height = max(1, (bitmap.height * scale).roundToInt())
    return Bitmap.createScaledBitmap(bitmap, width, height, true)
  }

  private companion object {
    const val JPEG_QUALITY = 82
    const val DATA_URL_PREFIX = "data:image/jpeg;base64,"
  }
}
