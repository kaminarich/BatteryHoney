package battery.honey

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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import battery.honey.ui.theme.BatteryHoneyTheme
import battery.honey.ui.theme.HoneyShapes
import battery.honey.ui.theme.HoneySpacing
import battery.honey.ui.theme.HoneyTypography
import battery.honey.ui.theme.LocalHoneyTokens
import battery.honey.ui.theme.PowerProfile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

class OverlayActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val prefs = getSharedPreferences("BatteryHoneyPrefs", MODE_PRIVATE)
        val initialGate = RootUtils.gateStatus(this)
        if (initialGate != RootUtils.GATE_OK) {
            stopService(Intent(this, HoneyService::class.java))
            Thread { RootUtils.stopAllDaemons() }.start()
        }

        setContent {
            val activeProfile = remember {
                PowerProfile.fromKey(prefs.getString("cpu_mode", "Balance"))
            }
            BatteryHoneyTheme(profile = activeProfile) {
                val tokens = LocalHoneyTokens.current
                var visible by remember { mutableStateOf(false) }
                LaunchedEffect(Unit) { visible = true }

                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(Color.Black.copy(alpha = 0.48f))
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
                            shape = HoneyShapes.card,
                            border = tokens.cardBorder,
                            colors = CardDefaults.cardColors(containerColor = tokens.surface),
                            elevation = CardDefaults.cardElevation(defaultElevation = 0.dp)
                        ) {
                            Column(
                                modifier = Modifier
                                    .padding(HoneySpacing.md)
                                    .verticalScroll(rememberScrollState())
                            ) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    Surface(
                                        shape = HoneyShapes.control,
                                        color = tokens.accentContainer
                                    ) {
                                        Icon(
                                            imageVector = Icons.Filled.Bolt,
                                            contentDescription = null,
                                            tint = tokens.accent,
                                            modifier = Modifier
                                                .padding(HoneySpacing.xs)
                                                .size(20.dp)
                                        )
                                    }
                                    Spacer(Modifier.width(HoneySpacing.sm))
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = "Battery Honey",
                                            style = HoneyTypography.cardTitle,
                                            color = tokens.textPrimary,
                                        )
                                        Text(
                                            text = "Quick controls",
                                            style = HoneyTypography.caption,
                                            color = tokens.textSecondary
                                        )
                                    }
                                    IconButton(onClick = { finish() }) {
                                        Icon(
                                            imageVector = Icons.Filled.Close,
                                            contentDescription = "Close",
                                            tint = tokens.textSecondary,
                                        )
                                    }
                                }

                                Spacer(Modifier.height(HoneySpacing.md))
                                if (initialGate == RootUtils.GATE_OK) {
                                    QSSettingsList(prefs = prefs)
                                } else {
                                    Text(
                                        text = if (initialGate == RootUtils.GATE_REGION_LOCKED) {
                                            "Battery Honey is not available in your current region. Background controls are disabled."
                                        } else {
                                            "Application integrity verification failed. Please install an unmodified release."
                                        },
                                        style = HoneyTypography.caption,
                                        color = tokens.textSecondary,
                                        textAlign = TextAlign.Start,
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(vertical = HoneySpacing.sm)
                                    )
                                }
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
    val tokens = LocalHoneyTokens.current
    val scope = rememberCoroutineScope()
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
        scope.launch(Dispatchers.IO) {
            val intent = Intent(context, HoneyService::class.java)
            if (enabled) {
                if (!RootUtils.setupBinaries(context)) {
                    serviceOn = false
                    prefs.edit().putBoolean("service_on", false).apply()
                    return@launch
                }
                RootUtils.writeConfig(context, RootUtils.C_MODE, if (idleOn) "on" else "off")
                RootUtils.writeConfig(context, RootUtils.C_POWER, standbyPercent.roundToInt().toString())
                RootUtils.writeConfig(context, RootUtils.C_PSAVE, cpuPower.roundToInt().toString())
                RootUtils.writeConfig(
                    context,
                    RootUtils.C_CUT,
                    if (autoCutOn) autoCutVal.roundToInt().toString() else "0"
                )
                RootUtils.writeConfig(context, RootUtils.C_BYP, if (bypassOn) "on" else "off")
                context.startForegroundService(intent)
            } else {
                context.stopService(intent)
                RootUtils.stopAllDaemons()
            }
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(HoneySpacing.sm)) {
        ControlRow(
            title = "Master service",
            subtitle = if (serviceOn) "Controller is running" else "Enable to unlock controls",
            icon = Icons.Filled.PowerSettingsNew,
            checked = serviceOn,
            enabled = true,
            onCheckedChange = { setService(it) }
        )

        ControlRow(
            title = "Idle powersave",
            subtitle = "Standby ${standbyPercent.roundToInt()}% cluster cap",
            icon = Icons.Filled.Memory,
            checked = idleOn,
            enabled = serviceOn,
            onCheckedChange = { checked ->
                idleOn = checked
                prefs.edit().putBoolean("idle_on", checked).apply()
                scope.launch(Dispatchers.IO) {
                    RootUtils.writeConfig(context, RootUtils.C_MODE, if (checked) "on" else "off")
                }
            }
        )

        if (idleOn && serviceOn) {
            Column(modifier = Modifier.padding(horizontal = HoneySpacing.xs)) {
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
                        scope.launch(Dispatchers.IO) {
                            RootUtils.writeConfig(context, RootUtils.C_POWER, v.toString())
                        }
                    },
                    valueRange = 30f..100f,
                    steps = 13,
                    colors = SliderDefaults.colors(
                        thumbColor = tokens.accent,
                        activeTrackColor = tokens.accent,
                        inactiveTrackColor = tokens.outlineStrong,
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
                        scope.launch(Dispatchers.IO) {
                            RootUtils.writeConfig(context, RootUtils.C_PSAVE, v.toString())
                        }
                    },
                    valueRange = 30f..100f,
                    steps = 6,
                    colors = SliderDefaults.colors(
                        thumbColor = tokens.accent,
                        activeTrackColor = tokens.accent,
                        inactiveTrackColor = tokens.outlineStrong,
                    )
                )
            }
        }

        ControlRow(
            title = "Auto Cut Charging",
            subtitle = "Stop at ${autoCutVal.roundToInt()}%",
            icon = Icons.Filled.BatteryChargingFull,
            checked = autoCutOn,
            enabled = serviceOn,
            onCheckedChange = { checked ->
                autoCutOn = checked
                if (checked && bypassOn) {
                    bypassOn = false
                    scope.launch(Dispatchers.IO) { RootUtils.writeConfig(context, RootUtils.C_BYP, "off") }
                }
                prefs.edit()
                    .putBoolean("autocut_on", autoCutOn)
                    .putBoolean("bypass_on", bypassOn)
                    .apply()
                scope.launch(Dispatchers.IO) {
                    RootUtils.writeConfig(
                        context,
                        RootUtils.C_CUT,
                        if (checked) autoCutVal.roundToInt().toString() else "0"
                    )
                }
            }
        )

        if (autoCutOn && serviceOn) {
            Column(modifier = Modifier.padding(horizontal = HoneySpacing.xs)) {
                Slider(
                    value = autoCutVal,
                    onValueChange = { autoCutVal = it },
                    onValueChangeFinished = {
                        val v = autoCutVal.roundToInt().coerceIn(10, 99)
                        autoCutVal = v.toFloat()
                        prefs.edit().putFloat("autocut_val", autoCutVal).apply()
                        scope.launch(Dispatchers.IO) {
                            RootUtils.writeConfig(context, RootUtils.C_CUT, v.toString())
                        }
                    },
                    valueRange = 10f..99f,
                    colors = SliderDefaults.colors(
                        thumbColor = tokens.accent,
                        activeTrackColor = tokens.accent,
                        inactiveTrackColor = tokens.outlineStrong,
                    )
                )
            }
        }

        ControlRow(
            title = "Bypass charging",
            subtitle = if (bypassOn) "Direct-power request active" else "Use supported charging bypass",
            icon = Icons.Filled.Bolt,
            checked = bypassOn,
            enabled = serviceOn,
            onCheckedChange = { checked ->
                bypassOn = checked
                if (checked && autoCutOn) {
                    autoCutOn = false
                    scope.launch(Dispatchers.IO) { RootUtils.writeConfig(context, RootUtils.C_CUT, "0") }
                }
                prefs.edit()
                    .putBoolean("bypass_on", bypassOn)
                    .putBoolean("autocut_on", autoCutOn)
                    .apply()
                scope.launch(Dispatchers.IO) {
                    RootUtils.writeConfig(context, RootUtils.C_BYP, if (checked) "on" else "off")
                }
            }
        )
    }
}

@Composable
private fun ControlRow(
    title: String,
    subtitle: String,
    icon: ImageVector,
    checked: Boolean,
    enabled: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val tokens = LocalHoneyTokens.current
    Surface(
        shape = HoneyShapes.control,
        color = tokens.surfaceSubtle,
        border = tokens.cardBorder,
        modifier = Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.45f)
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = HoneySpacing.sm, vertical = HoneySpacing.sm),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Surface(
                shape = CircleShape,
                color = tokens.accentContainer,
                modifier = Modifier.size(38.dp)
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = icon,
                        contentDescription = null,
                        tint = tokens.accent,
                        modifier = Modifier.size(20.dp)
                    )
                }
            }
            Spacer(Modifier.width(HoneySpacing.sm))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    style = HoneyTypography.label,
                    color = tokens.textPrimary,
                )
                Text(
                    text = subtitle,
                    style = HoneyTypography.caption,
                    color = tokens.textSecondary
                )
            }
            Switch(
                checked = checked,
                onCheckedChange = onCheckedChange,
                enabled = enabled,
                colors = SwitchDefaults.colors(
                    checkedThumbColor = Color.White,
                    checkedTrackColor = tokens.accent,
                    uncheckedThumbColor = tokens.textMuted,
                    uncheckedTrackColor = tokens.surface,
                    uncheckedBorderColor = tokens.outlineStrong,
                )
            )
        }
    }
}

@Composable
private fun ValueLabel(label: String, value: String) {
    val tokens = LocalHoneyTokens.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(
            text = label,
            style = HoneyTypography.caption,
            color = tokens.textSecondary
        )
        Text(
            text = value,
            style = HoneyTypography.value,
            color = tokens.onAccentContainer,
        )
    }
}
