package battery.honey

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Intent
import android.os.IBinder
import androidx.core.app.NotificationCompat

class HoneyService : Service() {

    private fun createNotificationChannel() {
        val channel = NotificationChannel(
            "HONEY_CHANNEL",
            "Battery Honey Service",
            NotificationManager.IMPORTANCE_LOW
        )
        val manager = getSystemService(NotificationManager::class.java)
        manager?.createNotificationChannel(channel)
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        RootUtils.stopAllDaemons()
        super.onDestroy()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        createNotificationChannel()
        val notification = NotificationCompat.Builder(this, "HONEY_CHANNEL")
            .setContentTitle("Battery Honey")
            .setContentText("Service is actively optimizing battery")
            .setSmallIcon(android.R.drawable.ic_lock_idle_charging)
            .build()

        startForeground(1, notification)

        // Never start or respawn-loop daemons when region-locked or integrity-failed
        if (RootUtils.gateStatus(this) != RootUtils.GATE_OK) {
            RootUtils.stopAllDaemons()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        if (getSharedPreferences("BatteryHoneyPrefs", MODE_PRIVATE).getBoolean("service_on", false)) {
            RootUtils.startAllDaemons(this)
        }
        return START_STICKY
    }
}
