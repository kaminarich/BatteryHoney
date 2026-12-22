package battery.honey

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED &&
            context.getSharedPreferences("BatteryHoneyPrefs", Context.MODE_PRIVATE)
                .getBoolean("service_on", false) &&
            RootUtils.gateStatus(context) == RootUtils.GATE_OK
        ) {
            context.startForegroundService(Intent(context, HoneyService::class.java))
        }
    }
}
