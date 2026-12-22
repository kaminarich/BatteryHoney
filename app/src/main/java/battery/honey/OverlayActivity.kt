package battery.honey

import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BatteryChargingFull
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Memory
import androidx.compose.material.icons.filled.PowerSettingsNew
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import battery.honey.ui.theme.BatteryHoneyTheme
import kotlin.math.roundToInt

private val PopupPerformance = Color(0xFF3478C7)
private val PopupCharge = Color(0xFF14866D)
private val PopupBypass = Color(0xFFE57A26)

class OverlayActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val prefs = getSharedPreferences("BatteryHoneyPrefs", MODE_PRIVATE)

        setContent {
            BatteryHoneyTheme {
                var visible by remember { mutableStateOf(false) }
                LaunchedEffect(Unit) { visible = true }

                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(Color.Black.copy(alpha = 0.45f))
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null
                        ) { finish() },
                    contentAlignment = Alignment.Center
                ) {
                    AnimatedVisibility(
                        visible = visible,
                        enter = fadeIn() + scaleIn(initialScale = 0.94f),
                        exit = fadeOut() + scaleOut(targetScale = 0.94f)
                    ) {
                        Card(
                            modifier = Modifier
                                .fillMaxWidth(0.92f)
                                .clickable(
                                    interactionSource = remember { MutableInteractionSource() },
                                    indication = null
                                ) {},
                            shape = RoundedCornerShape(26.dp),
                            colors = CardDefaults.cardColors(
                                containerColor = MaterialTheme.colorScheme.surface
                            ),
                            elevation = CardDefaults.cardElevation(defaultElevation = 10.dp)
                        ) {
                            Column(
                                modifier = Modifier
                                    .padding(20.dp)
                                    .verticalScroll(rememberScrollState())
                            ) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    Surface(
                                        shape = RoundedCornerShape(10.dp),
                                        color = MaterialTheme.colorScheme.primaryContainer
                                    ) {
                                        Icon(
                                            imageVector = Icons.Filled.Bolt,
                                            contentDescription = null,
                                            tint = MaterialTheme.colorScheme.onPrimaryContainer,
                                            modifier = Modifier
                                                .padding(8.dp)
                                                .size(20.dp)
                                        )
                                    }
                                    Spacer(Modifier.width(12.dp))
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = "Battery Honey",
                                            style = MaterialTheme.typography.titleMedium,
                                            fontWeight = FontWeight.Bold
                                        )
                                        Text(
                                            text = "Quick controls",
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant
                                        )
                                    }
                                    IconButton(onClick = { finish() }) {
                                        Icon(
                                            imageVector = Icons.Filled.Close,
                                            contentDescription = "Close"
                                        )
                                    }
                                }

                                Spacer(Modifier.height(14.dp))
                                QSSettingsList(prefs = prefs)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun QSSettingsList(prefs: SharedPreferences) {
    val context = LocalContext.current
    var serviceOn by remember { mutableStateOf(prefs.getBoolean("service_on", false)) }
    var idleOn by remember { mutableStateOf(prefs.getBoolean("idle_on", false)) }
    var cpuPower by remember { mutableFloatStateOf(prefs.getFloat("cpu_power_val", 100f).coerceIn(30f, 100f)) }
    var standbyPercent by remember {
        mutableFloatStateOf(prefs.getFloat("standby_power_val", 50f).coerceIn(30f, 100f))
    }
    var autoCutOn by remember { mutableStateOf(prefs.getBoolean("autocut_on", false)) }
    var autoCutVal by remember { mutableFloatStateOf(prefs.getFloat("autocut_val", 80f).coerceIn(10f, 99f)) }
    var bypassOn by remember { mutableStateOf(prefs.getBoolean("bypass_on", false)) }

    fun setService(enabled: Boolean) {
        serviceOn = enabled
        prefs.edit().putBoolean("service_on", enabled).apply()
        val intent = Intent(context, HoneyService::class.java)
        if (enabled) {
            RootUtils.writeConfig("mode.txt", if (idleOn) "on" else "off")
            RootUtils.writeConfig("power.txt", standbyPercent.roundToInt().toString())
            RootUtils.writeConfig("powersave.txt", cpuPower.roundToInt().toString())
            RootUtils.writeConfig("autocut.txt", if (autoCutOn) autoCutVal.roundToInt().toString() else "0")
            RootUtils.writeConfig("bypass.txt", if (bypassOn) "on" else "off")
            context.startForegroundService(intent)
        } else {
            context.stopService(intent)
            RootUtils.stopAllDaemons()
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        ControlRow(
            title = "Master service",
            subtitle = if (serviceOn) "Controller is running" else "Enable to unlock controls",
            icon = Icons.Filled.PowerSettingsNew,
            accent = MaterialTheme.colorScheme.primary,
            checked = serviceOn,
            enabled = true,
            onCheckedChange = { setService(it) }
        )

        ControlRow(
            title = "Idle powersave",
            subtitle = "Standby ${standbyPercent.roundToInt()}% cluster cap",
            icon = Icons.Filled.Memory,
            accent = PopupPerformance,
            checked = idleOn,
            enabled = serviceOn,
            onCheckedChange = { checked ->
                idleOn = checked
                prefs.edit().putBoolean("idle_on", checked).apply()
                RootUtils.writeConfig("mode.txt", if (checked) "on" else "off")
            }
        )

        if (idleOn && serviceOn) {
            Column(modifier = Modifier.padding(horizontal = 6.dp)) {
                ValueLabel(
                    label = "Standby CPU limit",
                    value = "${standbyPercent.roundToInt()}%"
                )
                Slider(
                    value = standbyPercent,
                    onValueChange = { standbyPercent = it },
                    onValueChangeFinished = {
                        val v = standbyPercent.roundToInt().coerceIn(30, 100)
                        standbyPercent = v.toFloat()
                        prefs.edit().putFloat("standby_power_val", standbyPercent).apply()
                        RootUtils.writeConfig("power.txt", v.toString())
                    },
                    valueRange = 30f..100f,
                    steps = 13,
                    colors = SliderDefaults.colors(
                        thumbColor = PopupPerformance,
                        activeTrackColor = PopupPerformance
                    )
                )

                ValueLabel(
                    label = "Screen-on CPU limit",
                    value = if (cpuPower.roundToInt() >= 100) "Unrestricted" else "${cpuPower.roundToInt()}%"
                )
                Slider(
                    value = cpuPower,
                    onValueChange = { cpuPower = it },
                    onValueChangeFinished = {
                        val v = cpuPower.roundToInt().coerceIn(30, 100)
                        cpuPower = v.toFloat()
                        prefs.edit().putFloat("cpu_power_val", cpuPower).apply()
                        RootUtils.writeConfig("powersave.txt", v.toString())
                    },
                    valueRange = 30f..100f,
                    steps = 6,
                    colors = SliderDefaults.colors(
                        thumbColor = PopupPerformance,
                        activeTrackColor = PopupPerformance
                    )
                )
            }
        }

        ControlRow(
            title = "Auto Cut Charging",
            subtitle = "Stop at ${autoCutVal.roundToInt()}%",
            icon = Icons.Filled.BatteryChargingFull,
            accent = PopupCharge,
            checked = autoCutOn,
            enabled = serviceOn,
            onCheckedChange = { checked ->
                autoCutOn = checked
                if (checked && bypassOn) {
                    bypassOn = false
                    RootUtils.writeConfig("bypass.txt", "off")
                }
                prefs.edit()
                    .putBoolean("autocut_on", autoCutOn)
                    .putBoolean("bypass_on", bypassOn)
                    .apply()
                RootUtils.writeConfig("autocut.txt", if (checked) autoCutVal.roundToInt().toString() else "0")
            }
        )

        if (autoCutOn && serviceOn) {
            Column(modifier = Modifier.padding(horizontal = 6.dp)) {
                Slider(
                    value = autoCutVal,
                    onValueChange = { autoCutVal = it },
                    onValueChangeFinished = {
                        val v = autoCutVal.roundToInt().coerceIn(10, 99)
                        autoCutVal = v.toFloat()
                        prefs.edit().putFloat("autocut_val", autoCutVal).apply()
                        RootUtils.writeConfig("autocut.txt", v.toString())
                    },
                    valueRange = 10f..99f,
                    colors = SliderDefaults.colors(
                        thumbColor = PopupCharge,
                        activeTrackColor = PopupCharge
                    )
                )
            }
        }

        ControlRow(
            title = "Bypass charging",
            subtitle = if (bypassOn) "Direct-power request active" else "Use supported charging bypass",
            icon = Icons.Filled.Bolt,
            accent = PopupBypass,
            checked = bypassOn,
            enabled = serviceOn,
            onCheckedChange = { checked ->
                bypassOn = checked
                if (checked && autoCutOn) {
                    autoCutOn = false
                    RootUtils.writeConfig("autocut.txt", "0")
                }
                prefs.edit()
                    .putBoolean("bypass_on", bypassOn)
                    .putBoolean("autocut_on", autoCutOn)
                    .apply()
                RootUtils.writeConfig("bypass.txt", if (checked) "on" else "off")
            }
        )
    }
}

@Composable
private fun ControlRow(
    title: String,
    subtitle: String,
    icon: ImageVector,
    accent: Color,
    checked: Boolean,
    enabled: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(18.dp),
        color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f),
        modifier = Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.45f)
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Surface(
                shape = CircleShape,
                color = accent.copy(alpha = 0.16f),
                modifier = Modifier.size(38.dp)
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = icon,
                        contentDescription = null,
                        tint = accent,
                        modifier = Modifier.size(20.dp)
                    )
                }
            }
            Spacer(Modifier.width(12.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold
                )
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
            Switch(
                checked = checked,
                onCheckedChange = onCheckedChange,
                enabled = enabled,
                colors = SwitchDefaults.colors(
                    checkedThumbColor = Color.White,
                    checkedTrackColor = accent
                )
            )
        }
    }
}

@Composable
private fun ValueLabel(label: String, value: String) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Text(
            text = value,
            style = MaterialTheme.typography.labelMedium,
            fontWeight = FontWeight.Bold
        )
    }
}
