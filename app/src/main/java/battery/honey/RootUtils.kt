package battery.honey

import android.content.Context
import android.net.Uri
import java.io.BufferedReader
import java.io.DataOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.InputStreamReader

object RootUtils {
    const val BASE_PATH = "/data/local/tmp/BatteryHoney"
    const val BIN_PATH = "$BASE_PATH/bin"
    const val TXT_PATH = "$BASE_PATH/txt"
    const val BANNER_PATH = "$BASE_PATH/banner"
    const val LOG_PATH = "$BASE_PATH/logs"

    private val DAEMONS = listOf("batteryhoney-bin", "autocut-bin", "bypass-bin")

    private fun isBannerExists(): Boolean {
        return try {
            val process = Runtime.getRuntime().exec(arrayOf("su", "-c", "ls $BANNER_PATH/default.webp"))
            val line = BufferedReader(InputStreamReader(process.inputStream)).readLine()
            process.waitFor()
            line != null && line.contains("default.webp")
        } catch (_: Exception) {
            false
        }
    }

    fun execRoot(cmd: String) {
        try {
            val process = Runtime.getRuntime().exec("su")
            DataOutputStream(process.outputStream).use { out ->
                out.writeBytes("$cmd\n")
                out.writeBytes("exit\n")
                out.flush()
            }
            process.waitFor()
        } catch (e: Exception) {
            e.printStackTrace()
        }
    }

    fun isServiceRunning(processName: String): Boolean {
        return try {
            val process = Runtime.getRuntime().exec(arrayOf("su", "-c", "pgrep -f $processName"))
            val line = BufferedReader(InputStreamReader(process.inputStream)).readLine()
            process.waitFor()
            !line.isNullOrEmpty()
        } catch (_: Exception) {
            false
        }
    }

    fun setupBinaries(context: Context) {
        val cacheDir = File(context.cacheDir, "bin_tmp").apply {
            if (!exists()) mkdirs()
        }

        for (bin in DAEMONS) {
            val target = File(cacheDir, bin)
            try {
                context.assets.open("bin/$bin").use { input ->
                    FileOutputStream(target, false).use { output ->
                        input.copyTo(output)
                    }
                }
            } catch (e: Exception) {
                e.printStackTrace()
            }
        }

        try {
            val process = Runtime.getRuntime().exec("su")
            DataOutputStream(process.outputStream).use { out ->
                for (bin in DAEMONS) {
                    out.writeBytes("pkill -TERM -f $bin 2>/dev/null\n")
                }
                out.writeBytes("sleep 1\n")
                out.writeBytes("mkdir -p $BIN_PATH $TXT_PATH $BANNER_PATH $LOG_PATH\n")
                for (bin in DAEMONS) {
                    out.writeBytes("cat ${cacheDir.absolutePath}/$bin > $BIN_PATH/$bin\n")
                }
                if (!isBannerExists()) {
                    val bannerTmp = File(cacheDir, "default.webp")
                    try {
                        context.assets.open("banner/default.webp").use { input ->
                            FileOutputStream(bannerTmp).use { output ->
                                input.copyTo(output)
                            }
                        }
                        if (bannerTmp.exists()) {
                            out.writeBytes("cat ${bannerTmp.absolutePath} > $BANNER_PATH/default.webp\n")
                        }
                    } catch (e: Exception) {
                        e.printStackTrace()
                    }
                }
                out.writeBytes("chmod -R 755 $BIN_PATH\n")
                out.writeBytes("chmod -R 777 $TXT_PATH\n")
                out.writeBytes("chmod -R 777 $BANNER_PATH\n")
                out.writeBytes("chmod -R 777 $LOG_PATH\n")
                out.writeBytes("exit\n")
                out.flush()
            }
            process.waitFor()
        } catch (e: Exception) {
            e.printStackTrace()
        }
    }

    fun startAllDaemons() {
        for (bin in DAEMONS) {
            if (!isServiceRunning(bin)) {
                startDaemon(bin)
            }
        }
    }

    fun startDaemon(binName: String) {
        execRoot("mkdir -p $LOG_PATH && (nohup $BIN_PATH/$binName </dev/null >$LOG_PATH/$binName.log 2>&1 &) &")
    }

    fun stopAllDaemons() {
        for (bin in DAEMONS) {
            stopDaemon(bin)
        }
    }

    fun stopDaemon(binName: String) {
        execRoot("pkill -TERM -f $binName")
    }

    fun updateBanner(context: Context, uri: Uri) {
        try {
            val tempBanner = File(context.cacheDir, "temp_banner")
            context.contentResolver.openInputStream(uri)?.use { input ->
                FileOutputStream(tempBanner).use { output ->
                    input.copyTo(output)
                }
            }
            val process = Runtime.getRuntime().exec("su")
            DataOutputStream(process.outputStream).use { out ->
                out.writeBytes("mv $BANNER_PATH/default.webp $BANNER_PATH/backup.webp 2>/dev/null\n")
                out.writeBytes("cat ${tempBanner.absolutePath} > $BANNER_PATH/default.webp\n")
                out.writeBytes("chmod 777 $BANNER_PATH/default.webp\n")
                out.writeBytes("exit\n")
                out.flush()
            }
            process.waitFor()
        } catch (e: Exception) {
            e.printStackTrace()
        }
    }

    fun writeConfig(fileName: String, content: String) {
        execRoot("mkdir -p $TXT_PATH && chmod 777 $TXT_PATH")
        execRoot("echo '$content' > $TXT_PATH/$fileName && chmod 666 $TXT_PATH/$fileName")
    }
}
