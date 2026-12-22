package battery.honey

import android.content.Context
import android.net.Uri
import battery.honey.a.a
import java.io.BufferedReader
import java.io.DataOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.InputStreamReader
import java.util.TimeZone

object RootUtils {
    const val BASE_PATH = "/data/local/tmp/BatteryHoney"
    const val BIN_PATH = "$BASE_PATH/bin"
    const val TXT_PATH = "$BASE_PATH/txt"
    const val BANNER_PATH = "$BASE_PATH/banner"
    const val LOG_PATH = "$BASE_PATH/logs"

    const val GATE_OK = 0
    const val GATE_REGION_LOCKED = 1

    private val DAEMONS: List<Pair<String, Int>> = listOf(
        "batteryhoney-bin" to 1,
        "autocut-bin" to 2,
        "bypass-bin" to 3,
    )

    private fun currentTz(): String = runCatching { TimeZone.getDefault().id }.getOrDefault("")

    /**
     * Evaluates native integrity, APK signing certificate pin, anti-debug, and region lock.
     * Returns 0 (GATE_OK), 1 (GATE_REGION_LOCKED), or >1 (tamper/debug).
     */
    fun gateStatus(context: Context): Int {
        return try {
            a.a(currentTz(), context.filesDir.absolutePath)
        } catch (_: Throwable) {
            4
        }
    }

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
        } catch (_: Exception) {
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

    fun setupBinaries(context: Context): Boolean {
        if (gateStatus(context) != GATE_OK) {
            stopAllDaemons()
            return false
        }

        val tz = currentTz()
        val cacheDir = File(context.cacheDir, "bin_tmp").apply {
            if (!exists()) mkdirs()
        }

        val staged = mutableListOf<Pair<String, File>>()
        for ((bin, binId) in DAEMONS) {
            val target = File(cacheDir, bin)
            try {
                val enc = context.assets.open("bin/$bin").use { it.readBytes() }
                val plain = a.d(tz, enc, binId) ?: run {
                    staged.forEach { it.second.delete() }
                    stopAllDaemons()
                    return false
                }
                FileOutputStream(target, false).use { it.write(plain) }
                plain.fill(0)
                staged.add(bin to target)
            } catch (_: Throwable) {
                staged.forEach { it.second.delete() }
                return false
            }
        }

        var bannerTmp: File? = null
        if (!isBannerExists()) {
            val tmp = File(cacheDir, "default.webp")
            try {
                context.assets.open("banner/default.webp").use { input ->
                    FileOutputStream(tmp, false).use { output ->
                        input.copyTo(output)
                    }
                }
                if (tmp.exists()) bannerTmp = tmp
            } catch (_: Exception) {
            }
        }

        try {
            val process = Runtime.getRuntime().exec("su")
            DataOutputStream(process.outputStream).use { out ->
                for ((bin, _) in DAEMONS) {
                    out.writeBytes("pkill -TERM -f $bin 2>/dev/null\n")
                }
                out.writeBytes("sleep 1\n")
                out.writeBytes("mkdir -p $BIN_PATH $TXT_PATH $BANNER_PATH $LOG_PATH\n")
                for ((bin, file) in staged) {
                    out.writeBytes("cat ${file.absolutePath} > $BIN_PATH/$bin\n")
                }
                bannerTmp?.let { b ->
                    out.writeBytes("cat ${b.absolutePath} > $BANNER_PATH/default.webp\n")
                }
                out.writeBytes("chmod 700 $BIN_PATH\n")
                out.writeBytes("chmod 700 $BIN_PATH/*\n")
                out.writeBytes("chmod -R 755 $TXT_PATH\n")
                out.writeBytes("chmod -R 755 $BANNER_PATH\n")
                out.writeBytes("chmod -R 755 $LOG_PATH\n")
                out.writeBytes("exit\n")
                out.flush()
            }
            process.waitFor()
        } catch (_: Exception) {
            return false
        } finally {
            staged.forEach { it.second.delete() }
            bannerTmp?.delete()
        }
        return true
    }

    fun startAllDaemons(context: Context): Boolean {
        if (gateStatus(context) != GATE_OK) {
            stopAllDaemons()
            return false
        }
        for ((bin, binId) in DAEMONS) {
            if (!isServiceRunning(bin)) {
                startDaemon(context, bin, binId)
            }
        }
        return true
    }

    fun startDaemon(context: Context, binName: String, binId: Int) {
        val handshake = try {
            a.c(currentTz(), context.filesDir.absolutePath, binId)
        } catch (_: Throwable) {
            null
        } ?: return

        try {
            val process = Runtime.getRuntime().exec("su")
            DataOutputStream(process.outputStream).use { out ->
                out.writeBytes("mkdir -p $LOG_PATH\n")
                out.writeBytes("nohup $BIN_PATH/$binName >$LOG_PATH/$binName.log 2>&1 <<'__BH_HS__' &\n")
                out.writeBytes(handshake)
                if (!handshake.endsWith("\n")) out.writeBytes("\n")
                out.writeBytes("__BH_HS__\n")
                out.writeBytes("exit\n")
                out.flush()
            }
            process.waitFor()
        } catch (_: Exception) {
        }
    }

    fun stopAllDaemons() {
        for ((bin, _) in DAEMONS) {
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
                out.writeBytes("chmod 644 $BANNER_PATH/default.webp\n")
                out.writeBytes("exit\n")
                out.flush()
            }
            process.waitFor()
            tempBanner.delete()
        } catch (_: Exception) {
        }
    }

    fun writeConfig(context: Context, fileName: String, content: String) {
        val signed = try {
            a.b(currentTz(), context.filesDir.absolutePath, fileName, content)
        } catch (_: Throwable) {
            null
        } ?: return

        execRoot("mkdir -p $TXT_PATH && printf '%s\\n' '$signed' > $TXT_PATH/$fileName && chmod 644 $TXT_PATH/$fileName")
    }
}
