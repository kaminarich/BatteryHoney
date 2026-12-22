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
    const val GATE_OK = 0
    const val GATE_REGION_LOCKED = 1

    const val C_MODE = 1
    const val C_POWER = 2
    const val C_PSAVE = 3
    const val C_CUT = 4
    const val C_BYP = 5

    private val DAEMON_IDS = intArrayOf(1, 2, 3)

    private fun currentTz(): String = runCatching { TimeZone.getDefault().id }.getOrDefault("")

    private fun suBin(): String? = runCatching { a.e(0, "") }.getOrNull()

    fun gateStatus(context: Context): Int {
        return try {
            a.a(currentTz(), context.filesDir.absolutePath)
        } catch (_: Throwable) {
            4
        }
    }

    fun bannerPath(): String = runCatching { a.e(6, "") }.getOrNull().orEmpty()

    private fun execRootOutput(cmd: String): String? {
        val su = suBin() ?: return null
        return try {
            val process = Runtime.getRuntime().exec(arrayOf(su, "-c", cmd))
            val line = BufferedReader(InputStreamReader(process.inputStream)).readLine()
            process.waitFor()
            line
        } catch (_: Exception) {
            null
        }
    }

    fun execRoot(cmd: String) {
        val su = suBin() ?: return
        try {
            val process = Runtime.getRuntime().exec(su)
            DataOutputStream(process.outputStream).use { out ->
                out.writeBytes(cmd)
                if (!cmd.endsWith("\n")) out.writeBytes("\n")
                out.writeBytes("exit\n")
                out.flush()
            }
            process.waitFor()
        } catch (_: Exception) {
        }
    }

    private fun isBannerExists(): Boolean {
        val cmd = runCatching { a.e(3, "") }.getOrNull() ?: return false
        return execRootOutput(cmd)?.trim() == "1"
    }

    fun isServiceRunning(binId: Int = 1): Boolean {
        val cmd = runCatching { a.e(2, binId.toString()) }.getOrNull() ?: return false
        return execRootOutput(cmd)?.trim() == "1"
    }

    /**
     * Verifies native gate, stops any previous daemons, and ensures default banner is staged.
     * Plaintext daemon ELFs are NEVER persisted on disk — they are decrypted ephemerally in
     * startDaemon() and self-unlinked by the daemon right after self-seal verification.
     */
    fun setupBinaries(context: Context): Boolean {
        if (gateStatus(context) != GATE_OK) {
            stopAllDaemons()
            return false
        }
        stopAllDaemons()

        if (!isBannerExists()) {
            val tmp = File(context.cacheDir, ".b0")
            try {
                context.assets.open("banner/default.webp").use { input ->
                    FileOutputStream(tmp, false).use { output ->
                        input.copyTo(output)
                    }
                }
                if (tmp.exists()) {
                    val cmd = runCatching { a.e(4, tmp.absolutePath) }.getOrNull()
                    if (!cmd.isNullOrEmpty()) execRoot(cmd)
                }
            } catch (_: Exception) {
            } finally {
                tmp.delete()
            }
        }
        return true
    }

    fun startAllDaemons(context: Context): Boolean {
        if (gateStatus(context) != GATE_OK) {
            stopAllDaemons()
            return false
        }
        for (binId in DAEMON_IDS) {
            if (!isServiceRunning(binId)) {
                startDaemon(context, binId)
            }
        }
        return true
    }

    fun startDaemon(context: Context, binId: Int) {
        val tz = currentTz()
        val assetPath = runCatching { a.e(7, binId.toString()) }.getOrNull() ?: return
        val staged = File(context.cacheDir, ".s$binId")
        try {
            val enc = context.assets.open(assetPath).use { it.readBytes() }
            val plain = a.d(tz, enc, binId) ?: run {
                stopAllDaemons()
                return
            }
            FileOutputStream(staged, false).use { it.write(plain) }
            plain.fill(0)
            val script = a.c(tz, context.filesDir.absolutePath, staged.absolutePath, binId) ?: return
            execRoot(script)
        } catch (_: Throwable) {
        } finally {
            staged.delete()
        }
    }

    fun stopAllDaemons() {
        val cmd = runCatching { a.e(1, "") }.getOrNull() ?: return
        execRoot(cmd)
    }

    fun updateBanner(context: Context, uri: Uri) {
        val tempBanner = File(context.cacheDir, ".b1")
        try {
            context.contentResolver.openInputStream(uri)?.use { input ->
                FileOutputStream(tempBanner, false).use { output ->
                    input.copyTo(output)
                }
            }
            val cmd = runCatching { a.e(5, tempBanner.absolutePath) }.getOrNull()
            if (!cmd.isNullOrEmpty()) execRoot(cmd)
        } catch (_: Exception) {
        } finally {
            tempBanner.delete()
        }
    }

    fun writeConfig(context: Context, cfgId: Int, content: String) {
        val cmd = try {
            a.b(currentTz(), context.filesDir.absolutePath, cfgId, content)
        } catch (_: Throwable) {
            null
        } ?: return
        execRoot(cmd)
    }
}
