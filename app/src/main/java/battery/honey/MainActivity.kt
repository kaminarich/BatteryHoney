package battery.honey

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.HapticFeedbackConstants
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BatteryChargingFull
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.GppBad
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Memory
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.PowerSettingsNew
import androidx.compose.material.icons.filled.PublicOff
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.filled.Wallpaper
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import battery.honey.ui.theme.BatteryHoneyTheme
import battery.honey.ui.theme.HoneyShapes
import battery.honey.ui.theme.HoneySpacing
import battery.honey.ui.theme.HoneyTypography
import battery.honey.ui.theme.LocalHoneyTokens
import battery.honey.ui.theme.PowerProfile
import coil.compose.AsyncImage
import coil.request.CachePolicy
import coil.request.ImageRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Locale
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

internal data class BatteryTelemetry(
    val capacity: Int = 0,
    val currentMa: Int = 0,
)

internal data class CpuTelemetry(
    val currentKhz: Long = 0L,
    val maxKhz: Long = 0L,
    val policyCount: Int = 0,
) {
    val utilizationPercent: Float
        get() = if (maxKhz > 0L) ((currentKhz * 100f) / maxKhz).coerceIn(0f, 100f) else 0f
}

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val prefs = getSharedPreferences("BatteryHoneyPrefs", MODE_PRIVATE)
        setContent {
            val initialProfile = remember {
                PowerProfile.fromKey(prefs.getString("cpu_mode", "Balance"))
            }
            BatteryHoneyTheme(profile = initialProfile) {
                val tokens = LocalHoneyTokens.current
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = tokens.canvas
                ) {
                    AppNavigation(context = this, prefs = prefs)
                }
            }
        }
    }
}

fun checkPermissions(context: Context): Boolean {
    val notifGranted = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
        ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.POST_NOTIFICATIONS
        ) == PackageManager.PERMISSION_GRANTED
    return notifGranted && Settings.canDrawOverlays(context)
}

@Composable
fun AppNavigation(context: Context, prefs: SharedPreferences) {
    var hasPermissions by remember { mutableStateOf(checkPermissions(context)) }
    var gateStatus by remember { mutableIntStateOf(RootUtils.gateStatus(context)) }
    val lifecycleOwner = LocalLifecycleOwner.current

    fun refreshGate() {
        gateStatus = RootUtils.gateStatus(context)
        hasPermissions = checkPermissions(context)
    }

    LaunchedEffect(gateStatus) {
        if (gateStatus != RootUtils.GATE_OK) {
            withContext(Dispatchers.IO) {
                runCatching { context.stopService(Intent(context, HoneyService::class.java)) }
                RootUtils.stopAllDaemons()
            }
        }
    }

    DisposableEffect(lifecycleOwner, context) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                refreshGate()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)

        val tzReceiver = object : BroadcastReceiver() {
            override fun onReceive(ctx: Context?, intent: Intent?) {
                refreshGate()
            }
        }
        val filter = IntentFilter(Intent.ACTION_TIMEZONE_CHANGED)
        runCatching {
            ContextCompat.registerReceiver(
                context,
                tzReceiver,
                filter,
                ContextCompat.RECEIVER_NOT_EXPORTED
            )
        }

        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            runCatching { context.unregisterReceiver(tzReceiver) }
        }
    }

    when {
        gateStatus == RootUtils.GATE_REGION_LOCKED -> {
            GateNoticeScreen(
                icon = Icons.Filled.PublicOff,
                title = "Not available in your region",
                message = "Battery Honey is not available in your current region. Background optimization has been paused and no system settings were changed. If your region changes, the app will work again automatically without reinstalling.",
                onRetry = { refreshGate() }
            )
        }
        gateStatus != RootUtils.GATE_OK -> {
            GateNoticeScreen(
                icon = Icons.Filled.GppBad,
                title = "Verification failed",
                message = "Battery Honey could not verify its application integrity. Please install an unmodified release build.",
                onRetry = { refreshGate() }
            )
        }
        hasPermissions -> {
            MainScreen(context = context, prefs = prefs)
        }
        else -> {
            PermissionScreen(
                context = context,
                onPermissionsUpdated = { hasPermissions = checkPermissions(context) }
            )
        }
    }
}

@Composable
private fun GateNoticeScreen(
    icon: ImageVector,
    title: String,
    message: String,
    onRetry: () -> Unit,
) {
    val tokens = LocalHoneyTokens.current
    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(HoneySpacing.lg),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center
    ) {
        Surface(
            shape = CircleShape,
            color = tokens.accentContainer,
            modifier = Modifier.size(64.dp)
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = tokens.accent,
                    modifier = Modifier.size(32.dp)
                )
            }
        }
        Spacer(Modifier.height(HoneySpacing.md))
        Text(
            text = title,
            style = HoneyTypography.heroTitle,
            color = tokens.textPrimary,
            textAlign = TextAlign.Center
        )
        Spacer(Modifier.height(HoneySpacing.xs))
        Text(
            text = message,
            style = HoneyTypography.caption,
            color = tokens.textSecondary,
            textAlign = TextAlign.Center
        )
        Spacer(Modifier.height(HoneySpacing.lg))
        Button(
            onClick = onRetry,
            modifier = Modifier.fillMaxWidth(),
            shape = HoneyShapes.control,
            colors = ButtonDefaults.buttonColors(
                containerColor = tokens.accent,
                contentColor = Color.White,
            )
        ) {
            Text(
                text = "Check again",
                style = HoneyTypography.label,
            )
        }
    }
}

@Composable
fun PermissionScreen(
    context: Context,
    onPermissionsUpdated: () -> Unit,
) {
    val tokens = LocalHoneyTokens.current
    var notifGranted by remember {
        mutableStateOf(
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
                ContextCompat.checkSelfPermission(
                    context,
                    Manifest.permission.POST_NOTIFICATIONS
                ) == PackageManager.PERMISSION_GRANTED
        )
    }
    var overlayGranted by remember { mutableStateOf(Settings.canDrawOverlays(context)) }

    val notificationLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        notifGranted = granted
        onPermissionsUpdated()
    }

    val overlayLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) {
        overlayGranted = Settings.canDrawOverlays(context)
        onPermissionsUpdated()
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(HoneySpacing.lg),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center
    ) {
        Surface(
            shape = CircleShape,
            color = tokens.accentContainer,
            modifier = Modifier.size(64.dp)
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(
                    imageVector = Icons.Filled.Bolt,
                    contentDescription = null,
                    tint = tokens.accent,
                    modifier = Modifier.size(32.dp)
                )
            }
        }
        Spacer(Modifier.height(HoneySpacing.md))
        Text(
            text = "Welcome to Battery Honey",
            style = HoneyTypography.heroTitle,
            color = tokens.textPrimary,
            textAlign = TextAlign.Center
        )
        Spacer(Modifier.height(HoneySpacing.xs))
        Text(
            text = "To provide background optimization and Quick Settings overlays, we need a couple of permissions.",
            style = HoneyTypography.caption,
            color = tokens.textSecondary,
            textAlign = TextAlign.Center
        )
        Spacer(Modifier.height(HoneySpacing.lg))

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Button(
                onClick = { notificationLauncher.launch(Manifest.permission.POST_NOTIFICATIONS) },
                enabled = !notifGranted,
                modifier = Modifier.fillMaxWidth(),
                shape = HoneyShapes.control,
                colors = ButtonDefaults.buttonColors(
                    containerColor = tokens.accent,
                    contentColor = Color.White,
                )
            ) {
                Icon(
                    imageVector = if (notifGranted) Icons.Filled.CheckCircle else Icons.Filled.Notifications,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp)
                )
                Spacer(Modifier.width(HoneySpacing.xs))
                Text(
                    text = if (notifGranted) "Notifications granted" else "Allow notifications",
                    style = HoneyTypography.label,
                )
            }
            Spacer(Modifier.height(HoneySpacing.sm))
        }

        Button(
            onClick = {
                val intent = Intent(
                    Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                    Uri.parse("package:${context.packageName}")
                )
                overlayLauncher.launch(intent)
            },
            enabled = !overlayGranted,
            modifier = Modifier.fillMaxWidth(),
            shape = HoneyShapes.control,
            colors = ButtonDefaults.buttonColors(
                containerColor = tokens.accent,
                contentColor = Color.White,
            )
        ) {
            Icon(
                imageVector = if (overlayGranted) Icons.Filled.CheckCircle else Icons.Filled.Tune,
                contentDescription = null,
                modifier = Modifier.size(18.dp)
            )
            Spacer(Modifier.width(HoneySpacing.xs))
            Text(
                text = if (overlayGranted) "Overlay permission granted" else "Allow Quick Settings overlay",
                style = HoneyTypography.label,
            )
        }
    }
}

internal fun profilePercentValue(profile: String): Int = when (profile) {
    "Powersave" -> 30
    "Responsive" -> 75
    else -> 50
}

private fun profileForPercent(percent: Int): String = when {
    percent <= 35 -> "Powersave"
    percent >= 70 -> "Responsive"
    else -> "Balance"
}

@Composable
fun MainScreen(context: Context, prefs: SharedPreferences) {
    val scope = rememberCoroutineScope()

    var isServiceOn by remember { mutableStateOf(prefs.getBoolean("service_on", false)) }
    var isIdleOn by remember { mutableStateOf(prefs.getBoolean("idle_on", false)) }
    var selectedProfile by remember { mutableStateOf(prefs.getString("cpu_mode", "Balance") ?: "Balance") }
    var standbyPowerValue by remember {
        mutableFloatStateOf(
            prefs.getFloat("standby_power_val", profilePercentValue(selectedProfile).toFloat())
                .coerceIn(30f, 100f)
        )
    }
    var cpuPowerValue by remember {
        mutableFloatStateOf(prefs.getFloat("cpu_power_val", 100f).coerceIn(30f, 100f))
    }
    var isAutoCutOn by remember { mutableStateOf(prefs.getBoolean("autocut_on", false)) }
    var autoCutValue by remember {
        mutableFloatStateOf(prefs.getFloat("autocut_val", 80f).coerceIn(10f, 99f))
    }
    var isBypassOn by remember { mutableStateOf(prefs.getBoolean("bypass_on", false)) }

    var daemonOnline by remember { mutableStateOf(false) }
    var bannerVersion by remember { mutableIntStateOf(0) }
    var aboutExpanded by remember { mutableStateOf(false) }

    var batteryTelemetry by remember { mutableStateOf(BatteryTelemetry()) }
    var cpuTelemetry by remember { mutableStateOf(CpuTelemetry()) }

    val activeProfile = PowerProfile.fromKey(selectedProfile)

    val bannerLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.GetContent()
    ) { uri ->
        if (uri != null) {
            scope.launch(Dispatchers.IO) {
                RootUtils.updateBanner(context, uri)
                bannerVersion += 1
            }
        }
    }

    LaunchedEffect(Unit) {
        while (true) {
            val (bat, cpu) = withContext(Dispatchers.IO) {
                readBatteryTelemetry(context) to readCpuPolicyTelemetry()
            }
            if (bat.capacity > 0 || batteryTelemetry.capacity == 0) {
                batteryTelemetry = bat
            }
            if (cpu.policyCount > 0 || cpuTelemetry.policyCount == 0) {
                cpuTelemetry = cpu
            }
            delay(1500L)
        }
    }

    LaunchedEffect(isServiceOn) {
        while (true) {
            daemonOnline = withContext(Dispatchers.IO) {
                isServiceOn && RootUtils.isServiceRunning(1)
            }
            delay(2500L)
        }
    }

    fun setServiceEnabled(enabled: Boolean) {
        isServiceOn = enabled
        prefs.edit().putBoolean("service_on", enabled).apply()
        scope.launch(Dispatchers.IO) {
            val intent = Intent(context, HoneyService::class.java)
            if (enabled) {
                if (!RootUtils.setupBinaries(context)) {
                    isServiceOn = false
                    daemonOnline = false
                    prefs.edit().putBoolean("service_on", false).apply()
                    return@launch
                }
                RootUtils.writeConfig(context, RootUtils.C_MODE, if (isIdleOn) "on" else "off")
                RootUtils.writeConfig(context, RootUtils.C_POWER, standbyPowerValue.roundToInt().toString())
                RootUtils.writeConfig(context, RootUtils.C_PSAVE, cpuPowerValue.roundToInt().toString())
                RootUtils.writeConfig(
                    context,
                    RootUtils.C_CUT,
                    if (isAutoCutOn) autoCutValue.roundToInt().toString() else "0"
                )
                RootUtils.writeConfig(context, RootUtils.C_BYP, if (isBypassOn) "on" else "off")
                context.startForegroundService(intent)
                delay(400L)
                daemonOnline = RootUtils.isServiceRunning(1)
            } else {
                context.stopService(intent)
                RootUtils.stopAllDaemons()
                daemonOnline = false
            }
        }
    }

    BatteryHoneyTheme(profile = activeProfile) {
        val tokens = LocalHoneyTokens.current

        Surface(
            modifier = Modifier.fillMaxSize(),
            color = tokens.canvas
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .statusBarsPadding()
                    .navigationBarsPadding()
                    .padding(horizontal = HoneySpacing.md, vertical = HoneySpacing.md)
            ) {
                HeroBannerCard(
                    context = context,
                    bannerVersion = bannerVersion,
                    isServiceOn = isServiceOn,
                    daemonOnline = daemonOnline,
                    onPickBanner = { bannerLauncher.launch("image/*") },
                )

                Spacer(Modifier.height(HoneySpacing.sm))

                // Live Battery & CPU Telemetry Gauges
                GaugeCluster(
                    battery = batteryTelemetry,
                    cpu = cpuTelemetry,
                )

                Spacer(Modifier.height(HoneySpacing.sm))

                // Master Service Toggle
                ToggleCard(
                    title = "Master service",
                    subtitle = if (isServiceOn) "System controls are available" else "Enable to unlock optimization controls",
                    icon = Icons.Filled.PowerSettingsNew,
                    checked = isServiceOn,
                    onCheckedChange = { setServiceEnabled(it) }
                )

                Spacer(Modifier.height(HoneySpacing.lg))
                SectionLabel(text = "SERVICE")
                Spacer(Modifier.height(HoneySpacing.xs))

                // Device Optimization Card
                ToggleCard(
                    title = "Device optimization",
                    subtitle = "Cluster-aware CPU & standby limiter",
                    icon = Icons.Filled.Memory,
                    checked = isIdleOn,
                    enabled = isServiceOn,
                    alwaysShowContent = true,
                    onCheckedChange = { checked ->
                        isIdleOn = checked
                        prefs.edit().putBoolean("idle_on", checked).apply()
                        scope.launch(Dispatchers.IO) {
                            RootUtils.writeConfig(context, RootUtils.C_MODE, if (checked) "on" else "off")
                        }
                    }
                ) {
                    Spacer(Modifier.height(HoneySpacing.md))
                    Text(
                        text = "STANDBY PROFILE",
                        style = HoneyTypography.sectionLabel,
                        color = tokens.textMuted,
                    )
                    Spacer(Modifier.height(HoneySpacing.xs))

                    val profiles = listOf("Powersave", "Balance", "Responsive")
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(HoneySpacing.xs)
                    ) {
                        for (profile in profiles) {
                            val isSelected = selectedProfile == profile
                            val pct = profilePercentValue(profile)
                            Surface(
                                shape = HoneyShapes.control,
                                color = if (isSelected) tokens.accentContainer else tokens.surfaceSubtle,
                                border = BorderStroke(
                                    width = if (isSelected) 1.5.dp else 1.dp,
                                    color = if (isSelected) tokens.accentBorder else tokens.outline
                                ),
                                modifier = Modifier
                                    .weight(1f)
                                    .clickable(enabled = isServiceOn) {
                                        selectedProfile = profile
                                        standbyPowerValue = pct.toFloat()
                                        prefs.edit()
                                            .putString("cpu_mode", profile)
                                            .putFloat("standby_power_val", standbyPowerValue)
                                            .apply()
                                        scope.launch(Dispatchers.IO) {
                                            RootUtils.writeConfig(context, RootUtils.C_POWER, pct.toString())
                                        }
                                    }
                            ) {
                                Column(
                                    modifier = Modifier.padding(
                                        vertical = HoneySpacing.xs + 2.dp,
                                        horizontal = HoneySpacing.xxs
                                    ),
                                    horizontalAlignment = Alignment.CenterHorizontally
                                ) {
                                    Text(
                                        text = profile,
                                        style = HoneyTypography.label.copy(
                                            fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium
                                        ),
                                        color = if (isSelected) tokens.onAccentContainer else tokens.textPrimary
                                    )
                                    Text(
                                        text = "$pct%",
                                        style = HoneyTypography.caption,
                                        color = if (isSelected) tokens.onAccentContainer.copy(alpha = 0.85f) else tokens.textSecondary
                                    )
                                }
                            }
                        }
                    }

                    Spacer(Modifier.height(HoneySpacing.md))
                    PhysicalLimitSlider(
                        label = "Standby CPU limit (power.txt)",
                        value = standbyPowerValue,
                        onValueChange = { standbyPowerValue = it },
                        onValueChangeFinished = {
                            val pct = standbyPowerValue.roundToInt().coerceIn(30, 100)
                            standbyPowerValue = pct.toFloat()
                            selectedProfile = profileForPercent(pct)
                            prefs.edit()
                                .putString("cpu_mode", selectedProfile)
                                .putFloat("standby_power_val", standbyPowerValue)
                                .apply()
                            scope.launch(Dispatchers.IO) {
                                RootUtils.writeConfig(context, RootUtils.C_POWER, pct.toString())
                            }
                        },
                        valueRange = 30f..100f,
                        minLabel = "30%",
                        maxLabel = "100%",
                        anchorPoints = setOf(30, 50, 75),
                        unrestrictedAtMax = true,
                        enabled = isServiceOn,
                    )

                    Spacer(Modifier.height(HoneySpacing.md))
                    PhysicalLimitSlider(
                        label = "Screen-on CPU limit",
                        value = cpuPowerValue,
                        onValueChange = { cpuPowerValue = it },
                        onValueChangeFinished = {
                            val pct = cpuPowerValue.roundToInt().coerceIn(30, 100)
                            cpuPowerValue = pct.toFloat()
                            prefs.edit().putFloat("cpu_power_val", cpuPowerValue).apply()
                            scope.launch(Dispatchers.IO) {
                                RootUtils.writeConfig(context, RootUtils.C_PSAVE, pct.toString())
                            }
                        },
                        valueRange = 30f..100f,
                        minLabel = "30%",
                        maxLabel = "100%",
                        anchorPoints = emptySet(),
                        unrestrictedAtMax = true,
                        enabled = isServiceOn,
                    )
                }

                Spacer(Modifier.height(HoneySpacing.lg))
                SectionLabel(text = "CHARGING")
                Spacer(Modifier.height(HoneySpacing.xs))

                // Charge Limit Card
                ToggleCard(
                    title = "Charge limit",
                    subtitle = "Stop charging at a target level",
                    icon = Icons.Filled.BatteryChargingFull,
                    checked = isAutoCutOn,
                    enabled = isServiceOn,
                    onCheckedChange = { checked ->
                        isAutoCutOn = checked
                        if (checked && isBypassOn) {
                            isBypassOn = false
                            scope.launch(Dispatchers.IO) { RootUtils.writeConfig(context, RootUtils.C_BYP, "off") }
                        }
                        prefs.edit()
                            .putBoolean("autocut_on", isAutoCutOn)
                            .putBoolean("bypass_on", isBypassOn)
                            .apply()
                        scope.launch(Dispatchers.IO) {
                            RootUtils.writeConfig(
                                context,
                                RootUtils.C_CUT,
                                if (checked) autoCutValue.roundToInt().toString() else "0"
                            )
                        }
                    }
                ) {
                    Spacer(Modifier.height(HoneySpacing.md))
                    PhysicalLimitSlider(
                        label = "Stop charging at",
                        value = autoCutValue,
                        onValueChange = { autoCutValue = it },
                        onValueChangeFinished = {
                            val v = autoCutValue.roundToInt().coerceIn(10, 99)
                            autoCutValue = v.toFloat()
                            prefs.edit().putFloat("autocut_val", autoCutValue).apply()
                            scope.launch(Dispatchers.IO) {
                                RootUtils.writeConfig(context, RootUtils.C_CUT, v.toString())
                            }
                        },
                        valueRange = 10f..99f,
                        minLabel = "10%",
                        maxLabel = "99%",
                        anchorPoints = emptySet(),
                        unrestrictedAtMax = false,
                        enabled = isServiceOn,
                    )
                }

                Spacer(Modifier.height(HoneySpacing.sm))

                // Bypass Charging Card
                ToggleCard(
                    title = "Bypass charging",
                    subtitle = "Use direct power on supported devices",
                    icon = Icons.Filled.Bolt,
                    checked = isBypassOn,
                    enabled = isServiceOn,
                    onCheckedChange = { checked ->
                        isBypassOn = checked
                        if (checked && isAutoCutOn) {
                            isAutoCutOn = false
                            scope.launch(Dispatchers.IO) { RootUtils.writeConfig(context, RootUtils.C_CUT, "0") }
                        }
                        prefs.edit()
                            .putBoolean("bypass_on", isBypassOn)
                            .putBoolean("autocut_on", isAutoCutOn)
                            .apply()
                        scope.launch(Dispatchers.IO) {
                            RootUtils.writeConfig(context, RootUtils.C_BYP, if (checked) "on" else "off")
                        }
                    }
                )

                Spacer(Modifier.height(HoneySpacing.lg))
                SectionLabel(text = "SYSTEM")
                Spacer(Modifier.height(HoneySpacing.xs))

                DeviceInfoCard(
                    policyCount = cpuTelemetry.policyCount,
                    enabled = isServiceOn
                )

                Spacer(Modifier.height(HoneySpacing.sm))

                // How it works expandable card
                Card(
                    shape = HoneyShapes.card,
                    colors = CardDefaults.cardColors(containerColor = tokens.surface),
                    border = tokens.cardBorder,
                    elevation = CardDefaults.cardElevation(defaultElevation = 0.dp),
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable { aboutExpanded = !aboutExpanded }
                ) {
                    Column(modifier = Modifier.padding(HoneySpacing.md)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Icon(
                                imageVector = Icons.Filled.Info,
                                contentDescription = null,
                                tint = tokens.accent,
                                modifier = Modifier.size(20.dp)
                            )
                            Spacer(Modifier.width(HoneySpacing.sm))
                            Text(
                                text = "How it works",
                                style = HoneyTypography.cardTitle,
                                color = tokens.textPrimary,
                                modifier = Modifier.weight(1f)
                            )
                            Icon(
                                imageVector = if (aboutExpanded) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                                contentDescription = "Expand information",
                                tint = tokens.textSecondary
                            )
                        }
                        AnimatedVisibility(visible = aboutExpanded) {
                            Column(
                                modifier = Modifier.padding(top = HoneySpacing.md),
                                verticalArrangement = Arrangement.spacedBy(HoneySpacing.sm)
                            ) {
                                AboutItem(
                                    title = "Device Optimization",
                                    description = "Detects each CPU cluster dynamically via cpufreq policies, applies exact kHz percentage limits on standby, and restores every cluster to its own hardware bounds when the screen turns on."
                                )
                                AboutItem(
                                    title = "Charge limit",
                                    description = "Stops charging at the selected battery level and restores charging below it."
                                )
                                AboutItem(
                                    title = "Bypass",
                                    description = "Requests direct-power mode through supported kernel charging nodes."
                                )
                            }
                        }
                    }
                }

                Spacer(Modifier.height(HoneySpacing.lg))
            }
        }
    }
}

@Composable
private fun HeroBannerCard(
    context: Context,
    bannerVersion: Int,
    isServiceOn: Boolean,
    daemonOnline: Boolean,
    onPickBanner: () -> Unit,
) {
    val tokens = LocalHoneyTokens.current
    val statusText = when {
        !isServiceOn -> "Service inactive"
        daemonOnline -> "Native controller online"
        else -> "Controller starting"
    }
    val statusDotColor = when {
        daemonOnline -> tokens.accent
        isServiceOn -> tokens.accent.copy(alpha = 0.78f)
        else -> tokens.accent.copy(alpha = 0.42f)
    }

    Card(
        shape = HoneyShapes.card,
        border = tokens.cardBorder,
        elevation = CardDefaults.cardElevation(defaultElevation = 0.dp),
        modifier = Modifier
            .fillMaxWidth()
            .height(188.dp)
            .clickable { onPickBanner() }
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            val bannerFile = File(RootUtils.bannerPath())
            val modelData: Any = if (bannerFile.exists()) {
                bannerFile
            } else {
                "file:///android_asset/banner/default.webp"
            }

            // Right-biased crop preserves the full character & trims blank left margin
            AsyncImage(
                model = ImageRequest.Builder(context)
                    .data(modelData)
                    .memoryCachePolicy(CachePolicy.DISABLED)
                    .diskCachePolicy(CachePolicy.DISABLED)
                    .setParameter("v", bannerVersion, memoryCacheKey = null)
                    .crossfade(true)
                    .build(),
                contentDescription = "Banner",
                contentScale = ContentScale.Crop,
                alignment = BiasAlignment(horizontalBias = 0.72f, verticalBias = -0.25f),
                modifier = Modifier.fillMaxSize()
            )

            // Directional reading scrim: keeps character vibrant on upper-right while anchoring text on bottom-left
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.horizontalGradient(
                            0.0f to Color(0xFF0A0D12).copy(alpha = 0.46f),
                            0.38f to Color(0xFF0A0D12).copy(alpha = 0.18f),
                            0.62f to Color.Transparent,
                            1.0f to Color.Transparent,
                        )
                    )
            )
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.verticalGradient(
                            0.0f to Color.Transparent,
                            0.42f to Color.Transparent,
                            0.68f to Color(0xFF0A0D12).copy(alpha = 0.42f),
                            1.0f to Color(0xFF0A0D12).copy(alpha = 0.84f),
                        )
                    )
            )

            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(HoneySpacing.md),
                verticalArrangement = Arrangement.SpaceBetween
            ) {
                // Status pill cleanly integrated in top-left negative space
                Surface(
                    shape = HoneyShapes.pill,
                    color = Color(0xFF0E1115).copy(alpha = 0.68f),
                    border = BorderStroke(1.dp, tokens.accentBorder)
                ) {
                    Row(
                        modifier = Modifier.padding(
                            horizontal = HoneySpacing.sm,
                            vertical = HoneySpacing.xxs + 2.dp
                        ),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Box(
                            modifier = Modifier
                                .size(7.dp)
                                .clip(CircleShape)
                                .background(statusDotColor)
                        )
                        Spacer(Modifier.width(HoneySpacing.xs))
                        Text(
                            text = statusText,
                            style = HoneyTypography.caption.copy(fontWeight = FontWeight.Medium),
                            color = Color.White,
                            maxLines = 1,
                        )
                    }
                }

                // Bottom title block + unobtrusive banner-picker button aligned on bottom-right scrim
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.Bottom,
                ) {
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(2.dp)
                    ) {
                        Text(
                            text = "Battery Honey",
                            style = HoneyTypography.heroTitle,
                            color = Color.White,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = "v8.1 Awaken · Cluster-aware CPU & charging engine",
                            style = HoneyTypography.caption,
                            color = Color.White.copy(alpha = 0.86f),
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Spacer(Modifier.width(HoneySpacing.sm))
                    Surface(
                        shape = CircleShape,
                        color = Color(0xFF0E1115).copy(alpha = 0.56f),
                        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.20f)),
                        modifier = Modifier.size(32.dp)
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(
                                imageVector = Icons.Filled.Wallpaper,
                                contentDescription = "Change banner",
                                tint = Color.White.copy(alpha = 0.92f),
                                modifier = Modifier.size(16.dp)
                            )
                        }
                    }
                }
            }
        }
    }
}

private const val GAUGE_START_ANGLE = 150f
private const val GAUGE_SWEEP_ANGLE = 240f
private const val GAUGE_TICK_COUNT = 20

@Composable
private fun GaugeCluster(
    battery: BatteryTelemetry,
    cpu: CpuTelemetry,
) {
    val tokens = LocalHoneyTokens.current
    val isLowBattery = battery.capacity in 1..15
    val currentSign = if (battery.currentMa >= 0) "+" else ""

    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(HoneySpacing.sm)
    ) {
        InstrumentGaugePod(
            title = "BATTERY",
            progress = battery.capacity / 100f,
            valueNumber = "${battery.capacity}",
            valueUnit = "%",
            minLabel = "0%",
            maxLabel = "100%",
            subText = "$currentSign${battery.currentMa} mA",
            accentColor = if (isLowBattery) tokens.danger else tokens.accent,
            accentEndColor = if (isLowBattery) tokens.warning else tokens.accentSecondary,
            modifier = Modifier.weight(1f)
        )
        InstrumentGaugePod(
            title = "CPU",
            progress = cpu.utilizationPercent / 100f,
            valueNumber = formatGhz(cpu.currentKhz),
            valueUnit = "GHz",
            minLabel = "0",
            maxLabel = if (cpu.maxKhz > 0L) "${formatGhz(cpu.maxKhz)} GHz" else "--",
            subText = if (cpu.policyCount > 0) "${cpu.policyCount} clusters · max ${formatGhz(cpu.maxKhz)}" else "Reading sysfs...",
            accentColor = tokens.accent,
            accentEndColor = tokens.accentSecondary,
            modifier = Modifier.weight(1f)
        )
    }
}

@Composable
private fun InstrumentGaugePod(
    title: String,
    progress: Float,
    valueNumber: String,
    valueUnit: String,
    minLabel: String,
    maxLabel: String,
    subText: String,
    accentColor: Color,
    accentEndColor: Color,
    modifier: Modifier = Modifier,
) {
    val tokens = LocalHoneyTokens.current
    val animatedProgress by animateFloatAsState(
        targetValue = progress.coerceIn(0f, 1f),
        animationSpec = spring(
            dampingRatio = Spring.DampingRatioNoBouncy,
            stiffness = 95f,
        ),
        label = "instrumentGaugeProgress"
    )
    val animatedAccent by animateColorAsState(
        targetValue = accentColor,
        animationSpec = tween(durationMillis = 320),
        label = "instrumentGaugeAccent"
    )
    val animatedAccentEnd by animateColorAsState(
        targetValue = accentEndColor,
        animationSpec = tween(durationMillis = 320),
        label = "instrumentGaugeAccentEnd"
    )

    Card(
        shape = HoneyShapes.card,
        colors = CardDefaults.cardColors(containerColor = tokens.surface),
        border = tokens.cardBorder,
        elevation = CardDefaults.cardElevation(defaultElevation = 0.dp),
        modifier = modifier
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(HoneySpacing.md),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            Text(
                text = title,
                style = HoneyTypography.sectionLabel,
                color = tokens.textMuted,
            )
            Spacer(Modifier.height(HoneySpacing.xs))

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(100.dp),
            ) {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val strokeWidth = 6.dp.toPx()
                    val tipOuterR = 4.4.dp.toPx() // 8.8dp diameter = 1.47x stroke width (ring included)
                    val tipInnerR = 1.8.dp.toPx()
                    val edgeMargin = tipOuterR + 1.dp.toPx()

                    val maxRWidth = (size.width - edgeMargin * 2f) / 2f
                    val maxRHeight = (size.height - edgeMargin * 2f) / 1.5f
                    val radius = minOf(maxRWidth, maxRHeight).coerceAtLeast(24.dp.toPx())

                    val cx = size.width / 2f
                    // Anchor arc ends tightly to bottom of dial box so scale labels sit directly underneath
                    val cy = size.height - edgeMargin - radius * 0.5f
                    val arcTopLeft = Offset(cx - radius, cy - radius)
                    val arcSize = Size(radius * 2f, radius * 2f)

                    // 1. Concentric tick ring inside the track (5 major, 16 minor)
                    val tickOuterR = radius - strokeWidth / 2f - 4.5.dp.toPx()
                    val majorLen = 5.5.dp.toPx()
                    val minorLen = 3.dp.toPx()
                    val majorStroke = 1.5.dp.toPx()
                    val minorStroke = 1.dp.toPx()

                    val inactiveMajorColor = if (tokens.isDark) {
                        tokens.outlineStrong.copy(alpha = 0.95f)
                    } else {
                        tokens.textMuted.copy(alpha = 0.44f)
                    }
                    val inactiveMinorColor = if (tokens.isDark) {
                        tokens.outlineStrong.copy(alpha = 0.55f)
                    } else {
                        tokens.textMuted.copy(alpha = 0.24f)
                    }

                    for (i in 0..GAUGE_TICK_COUNT) {
                        val frac = i.toFloat() / GAUGE_TICK_COUNT.toFloat()
                        val angleDeg = GAUGE_START_ANGLE + frac * GAUGE_SWEEP_ANGLE
                        val rad = Math.toRadians(angleDeg.toDouble())
                        val cosA = cos(rad).toFloat()
                        val sinA = sin(rad).toFloat()
                        val isMajor = i % 5 == 0
                        val isReached = frac <= animatedProgress + 0.005f
                        val innerR = tickOuterR - if (isMajor) majorLen else minorLen

                        val tickColor = when {
                            isReached && isMajor -> animatedAccent.copy(alpha = if (tokens.isDark) 0.85f else 0.78f)
                            isReached -> animatedAccent.copy(alpha = if (tokens.isDark) 0.42f else 0.36f)
                            isMajor -> inactiveMajorColor
                            else -> inactiveMinorColor
                        }

                        drawLine(
                            color = tickColor,
                            start = Offset(cx + innerR * cosA, cy + innerR * sinA),
                            end = Offset(cx + tickOuterR * cosA, cy + tickOuterR * sinA),
                            strokeWidth = if (isMajor) majorStroke else minorStroke,
                            cap = StrokeCap.Round,
                        )
                    }

                    // 2. Thin neutral track with rounded caps
                    drawArc(
                        color = if (tokens.isDark) {
                            tokens.outlineStrong.copy(alpha = 0.62f)
                        } else {
                            tokens.outlineStrong.copy(alpha = 0.76f)
                        },
                        startAngle = GAUGE_START_ANGLE,
                        sweepAngle = GAUGE_SWEEP_ANGLE,
                        useCenter = false,
                        topLeft = arcTopLeft,
                        size = arcSize,
                        style = Stroke(width = strokeWidth, cap = StrokeCap.Round)
                    )

                    // 3. Value arc in profile accent with subtle directional gradient
                    val sweep = (GAUGE_SWEEP_ANGLE * animatedProgress).coerceAtLeast(0f)
                    if (sweep > 0.5f) {
                        val startShade = lerp(animatedAccent, Color.Black, if (tokens.isDark) 0.14f else 0.10f)
                        val arcBrush = Brush.sweepGradient(
                            0.0f to startShade,
                            0.40f to animatedAccent,
                            0.67f to animatedAccentEnd,
                            0.74f to animatedAccentEnd,
                            1.0f to startShade,
                            center = Offset(cx, cy),
                        )
                        rotate(degrees = GAUGE_START_ANGLE, pivot = Offset(cx, cy)) {
                            drawArc(
                                brush = arcBrush,
                                startAngle = 0f,
                                sweepAngle = sweep,
                                useCenter = false,
                                topLeft = arcTopLeft,
                                size = arcSize,
                                style = Stroke(width = strokeWidth, cap = StrokeCap.Round)
                            )
                        }
                    }

                    // 4. Proportional tip indicator dot (1.47x stroke width, accent ring + crisp white core)
                    val tipAngleRad = Math.toRadians((GAUGE_START_ANGLE + sweep).toDouble())
                    val tipCenter = Offset(
                        x = cx + radius * cos(tipAngleRad).toFloat(),
                        y = cy + radius * sin(tipAngleRad).toFloat(),
                    )
                    drawCircle(
                        color = animatedAccent,
                        radius = tipOuterR,
                        center = tipCenter,
                    )
                    drawCircle(
                        color = Color.White,
                        radius = tipInnerR,
                        center = tipCenter,
                    )
                }

                // Center hierarchy: optically centered value + baseline-aligned unit
                Row(
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(top = 48.dp),
                ) {
                    Text(
                        text = valueNumber,
                        style = HoneyTypography.gaugeNumber,
                        color = tokens.textPrimary,
                        maxLines = 1,
                        softWrap = false,
                        modifier = Modifier.alignByBaseline(),
                    )
                    if (valueUnit.isNotEmpty()) {
                        Spacer(Modifier.width(2.dp))
                        Text(
                            text = valueUnit,
                            style = HoneyTypography.gaugeUnit,
                            color = tokens.textSecondary,
                            maxLines = 1,
                            softWrap = false,
                            modifier = Modifier.alignByBaseline(),
                        )
                    }
                }
            }

            // Min / Max scale end labels tucked directly under the arc tips
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 2.dp, start = 4.dp, end = 4.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = minLabel,
                    style = HoneyTypography.gaugeScale,
                    color = tokens.textMuted,
                    maxLines = 1,
                )
                Text(
                    text = maxLabel,
                    style = HoneyTypography.gaugeScale,
                    color = tokens.textMuted,
                    maxLines = 1,
                )
            }

            Spacer(Modifier.height(HoneySpacing.xs))
            Text(
                text = subText,
                style = HoneyTypography.caption.copy(fontFeatureSettings = "tnum"),
                color = tokens.textSecondary,
                textAlign = TextAlign.Center,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

private fun applyAnchorMagnet(
    rawPercent: Float,
    minInt: Int,
    maxInt: Int,
    anchors: Set<Int>,
): Float {
    val clamped = rawPercent.coerceIn(minInt.toFloat(), maxInt.toFloat())
    if (anchors.isEmpty()) return clamped
    val nearest = anchors.minByOrNull { abs(clamped - it) } ?: return clamped
    val delta = clamped - nearest
    val absDelta = abs(delta)
    val captureRadius = 0.65f
    val influenceRadius = 1.65f
    if (absDelta <= captureRadius) return nearest.toFloat()
    if (absDelta >= influenceRadius) return clamped
    val s = (absDelta - captureRadius) / (influenceRadius - captureRadius)
    val smooth = s * s * (3f - 2f * s)
    val dir = if (delta >= 0f) 1f else -1f
    return (nearest + dir * influenceRadius * smooth).coerceIn(minInt.toFloat(), maxInt.toFloat())
}

@Composable
private fun PhysicalLimitSlider(
    label: String,
    value: Float,
    onValueChange: (Float) -> Unit,
    onValueChangeFinished: () -> Unit,
    valueRange: ClosedFloatingPointRange<Float>,
    minLabel: String,
    maxLabel: String,
    anchorPoints: Set<Int> = emptySet(),
    unrestrictedAtMax: Boolean = false,
    enabled: Boolean = true,
) {
    val tokens = LocalHoneyTokens.current
    val context = LocalContext.current
    val view = LocalView.current
    val scope = rememberCoroutineScope()

    val minInt = valueRange.start.roundToInt()
    val maxInt = valueRange.endInclusive.roundToInt()
    val span = (maxInt - minInt).coerceAtLeast(1).toFloat()
    val externalFraction = ((value - minInt) / span).coerceIn(0f, 1f)

    val reducedMotion = remember(context) {
        runCatching {
            Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1f,
            ) == 0f
        }.getOrDefault(false)
    }

    var isDragging by remember { mutableStateOf(false) }
    var dragTargetFraction by remember { mutableFloatStateOf(externalFraction) }
    var lastTickedInt by remember { mutableIntStateOf(value.roundToInt().coerceIn(minInt, maxInt)) }

    val thumbFractionAnim = remember { Animatable(externalFraction) }
    val tickBounceAnim = remember { Animatable(0f) }

    val currentOnValueChange by rememberUpdatedState(onValueChange)
    val currentOnFinished by rememberUpdatedState(onValueChangeFinished)
    val currentReducedMotion by rememberUpdatedState(reducedMotion)
    val currentAnchors by rememberUpdatedState(anchorPoints)

    // Smoothly chase finger during drag with sticky damped spring (or linear snap under reduced motion)
    LaunchedEffect(dragTargetFraction, isDragging, reducedMotion) {
        if (!isDragging) return@LaunchedEffect
        if (reducedMotion) {
            thumbFractionAnim.snapTo(dragTargetFraction)
        } else {
            thumbFractionAnim.animateTo(
                targetValue = dragTargetFraction,
                animationSpec = spring(
                    dampingRatio = 0.66f,
                    stiffness = 520f,
                ),
            )
        }
    }

    // Programmatic changes (e.g. tapping Powersave/Balance/Responsive or tapping track): expressive spring glide + settle
    LaunchedEffect(value, isDragging, reducedMotion) {
        if (isDragging) return@LaunchedEffect
        val clampedInt = value.roundToInt().coerceIn(minInt, maxInt)
        lastTickedInt = clampedInt
        val target = ((clampedInt - minInt) / span).coerceIn(0f, 1f)
        dragTargetFraction = target
        if (reducedMotion) {
            thumbFractionAnim.snapTo(target)
        } else {
            thumbFractionAnim.animateTo(
                targetValue = target,
                animationSpec = spring(
                    dampingRatio = 0.60f,
                    stiffness = 280f,
                ),
            )
        }
    }

    val thumbDragScale by animateFloatAsState(
        targetValue = if (isDragging && !reducedMotion) 1.15f else 1f,
        animationSpec = if (reducedMotion) tween(0) else spring(dampingRatio = 0.62f, stiffness = 420f),
        label = "sliderThumbDragScale",
    )
    val pillScale by animateFloatAsState(
        targetValue = if (isDragging && !reducedMotion) 1.09f else 1f,
        animationSpec = if (reducedMotion) tween(0) else spring(dampingRatio = 0.62f, stiffness = 420f),
        label = "sliderPillScale",
    )

    fun fireTickFeedback(percent: Int) {
        val isAnchor = percent in currentAnchors
        val hapticConst = if (isAnchor) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                HapticFeedbackConstants.CONFIRM
            } else {
                HapticFeedbackConstants.KEYBOARD_TAP
            }
        } else {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                HapticFeedbackConstants.SEGMENT_FREQUENT_TICK
            } else {
                HapticFeedbackConstants.CLOCK_TICK
            }
        }
        view.performHapticFeedback(hapticConst)

        if (!currentReducedMotion) {
            scope.launch {
                tickBounceAnim.snapTo(if (isAnchor) 0.11f else 0.055f)
                tickBounceAnim.animateTo(
                    targetValue = 0f,
                    animationSpec = spring(
                        dampingRatio = if (isAnchor) 0.48f else 0.54f,
                        stiffness = if (isAnchor) 760f else 900f,
                    ),
                )
            }
        }
    }

    // Live value derived directly from animated spring position so pill counts smoothly with thumb
    val animatedPercent = (minInt + thumbFractionAnim.value * span)
        .roundToInt()
        .coerceIn(minInt, maxInt)
    val pillText = if (unrestrictedAtMax && animatedPercent >= maxInt) {
        "Unrestricted"
    } else {
        "$animatedPercent%"
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.45f)
    ) {
        // Label + live animated percentage pill
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = label,
                style = HoneyTypography.label,
                color = tokens.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .weight(1f)
                    .padding(end = HoneySpacing.sm),
            )
            Surface(
                shape = HoneyShapes.pill,
                color = tokens.accentContainer,
                border = BorderStroke(
                    width = 1.dp,
                    color = if (isDragging) tokens.accentBorder else Color.Transparent,
                ),
                modifier = Modifier.graphicsLayer {
                    scaleX = pillScale
                    scaleY = pillScale
                },
            ) {
                Text(
                    text = pillText,
                    style = HoneyTypography.value,
                    color = tokens.onAccentContainer,
                    maxLines = 1,
                    modifier = Modifier.padding(
                        horizontal = HoneySpacing.sm,
                        vertical = HoneySpacing.xxs,
                    ),
                )
            }
        }

        Spacer(Modifier.height(HoneySpacing.xxs))

        // Tactile pill track + physical spring thumb
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(40.dp)
                .pointerInput(enabled, minInt, maxInt) {
                    if (!enabled) return@pointerInput

                    fun xToRawFraction(x: Float): Float {
                        val trackLeft = 4.dp.toPx()
                        val trackRight = size.width.toFloat() - 4.dp.toPx()
                        val baseThumbR = 10.dp.toPx()
                        val minThumbX = maxOf(
                            trackLeft + 26.dp.toPx(),
                            trackLeft + (trackRight - trackLeft) * 0.13f,
                        )
                        val maxThumbX = trackRight - baseThumbR
                        val travel = (maxThumbX - minThumbX).coerceAtLeast(1f)
                        return ((x - minThumbX) / travel).coerceIn(0f, 1f)
                    }

                    detectTapGestures { offset ->
                        val rawPercent = minInt + xToRawFraction(offset.x) * span
                        val warped = applyAnchorMagnet(rawPercent, minInt, maxInt, currentAnchors)
                        val snapped = warped.roundToInt().coerceIn(minInt, maxInt)
                        lastTickedInt = snapped
                        fireTickFeedback(snapped)
                        currentOnValueChange(snapped.toFloat())
                        currentOnFinished()
                    }
                }
                .pointerInput(enabled, minInt, maxInt) {
                    if (!enabled) return@pointerInput

                    fun xToRawFraction(x: Float): Float {
                        val trackLeft = 4.dp.toPx()
                        val trackRight = size.width.toFloat() - 4.dp.toPx()
                        val baseThumbR = 10.dp.toPx()
                        val minThumbX = maxOf(
                            trackLeft + 26.dp.toPx(),
                            trackLeft + (trackRight - trackLeft) * 0.13f,
                        )
                        val maxThumbX = trackRight - baseThumbR
                        val travel = (maxThumbX - minThumbX).coerceAtLeast(1f)
                        return ((x - minThumbX) / travel).coerceIn(0f, 1f)
                    }

                    fun handleDragX(x: Float) {
                        val rawPercent = minInt + xToRawFraction(x) * span
                        val warped = applyAnchorMagnet(rawPercent, minInt, maxInt, currentAnchors)
                        val snapped = warped.roundToInt().coerceIn(minInt, maxInt)
                        dragTargetFraction = ((warped - minInt) / span).coerceIn(0f, 1f)
                        if (snapped != lastTickedInt) {
                            lastTickedInt = snapped
                            fireTickFeedback(snapped)
                            currentOnValueChange(snapped.toFloat())
                        }
                    }

                    detectHorizontalDragGestures(
                        onDragStart = { offset ->
                            isDragging = true
                            handleDragX(offset.x)
                        },
                        onDragEnd = {
                            val finalInt = lastTickedInt.coerceIn(minInt, maxInt)
                            isDragging = false
                            currentOnValueChange(finalInt.toFloat())
                            currentOnFinished()
                        },
                        onDragCancel = {
                            val finalInt = lastTickedInt.coerceIn(minInt, maxInt)
                            isDragging = false
                            currentOnValueChange(finalInt.toFloat())
                            currentOnFinished()
                        },
                    ) { change, _ ->
                        change.consume()
                        handleDragX(change.position.x)
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val trackH = 12.dp.toPx()
                val trackR = trackH / 2f
                val trackLeft = 4.dp.toPx()
                val trackRight = size.width - 4.dp.toPx()
                val cy = size.height / 2f

                val baseThumbR = 10.dp.toPx()
                val thumbScale = thumbDragScale * (1f + tickBounceAnim.value)
                val currentThumbR = baseThumbR * thumbScale

                // Guaranteed minimum visible fill at minInt (30%) so track never looks empty
                val minThumbX = maxOf(
                    trackLeft + 26.dp.toPx(),
                    trackLeft + (trackRight - trackLeft) * 0.13f,
                )
                val maxThumbX = trackRight - baseThumbR
                val travel = (maxThumbX - minThumbX).coerceAtLeast(1f)

                val visualFrac = thumbFractionAnim.value
                val thumbX = (minThumbX + visualFrac * travel)
                    .coerceIn(trackLeft + baseThumbR, trackRight - baseThumbR)

                // 1. Unfilled neutral pill track
                drawRoundRect(
                    color = if (tokens.isDark) {
                        tokens.outlineStrong.copy(alpha = 0.60f)
                    } else {
                        tokens.outlineStrong.copy(alpha = 0.72f)
                    },
                    topLeft = Offset(trackLeft, cy - trackR),
                    size = Size(trackRight - trackLeft, trackH),
                    cornerRadius = CornerRadius(trackR, trackR),
                )

                // 2. Filled portion in profile accent with subtle gradient — locked 1:1 to thumbX
                val fillRight = (thumbX + trackR * 0.85f).coerceAtMost(trackRight)
                val fillWidth = (fillRight - trackLeft).coerceAtLeast(trackH)
                val fillStartShade = lerp(tokens.accent, Color.Black, if (tokens.isDark) 0.12f else 0.08f)
                val fillBrush = Brush.horizontalGradient(
                    colors = listOf(fillStartShade, tokens.accent, tokens.accentSecondary),
                    startX = trackLeft,
                    endX = fillRight,
                )
                drawRoundRect(
                    brush = fillBrush,
                    topLeft = Offset(trackLeft, cy - trackR),
                    size = Size(fillWidth, trackH),
                    cornerRadius = CornerRadius(trackR, trackR),
                )

                // 3. Quiet detent pips for interior profile anchor points (50%, 75%)
                val pipRadius = 1.8.dp.toPx()
                for (anchor in anchorPoints) {
                    if (anchor in (minInt + 1) until maxInt) {
                        val aFrac = (anchor - minInt) / span
                        val ax = minThumbX + aFrac * travel
                        if (abs(ax - thumbX) > currentThumbR + 3.dp.toPx()) {
                            val isFilled = ax < thumbX
                            drawCircle(
                                color = if (isFilled) {
                                    Color.White.copy(alpha = 0.45f)
                                } else {
                                    tokens.textMuted.copy(alpha = if (tokens.isDark) 0.55f else 0.45f)
                                },
                                radius = pipRadius,
                                center = Offset(ax, cy),
                            )
                        }
                    }
                }

                // 4. Soft ambient drop shadow beneath the thumb
                val shadowOffsetY = if (isDragging) 2.5.dp.toPx() else 1.5.dp.toPx()
                val shadowRadius = currentThumbR + if (isDragging) 6.dp.toPx() else 4.5.dp.toPx()
                drawCircle(
                    brush = Brush.radialGradient(
                        colors = listOf(
                            Color.Black.copy(alpha = if (tokens.isDark) 0.42f else 0.22f),
                            Color.Transparent,
                        ),
                        center = Offset(thumbX, cy + shadowOffsetY),
                        radius = shadowRadius,
                    ),
                    radius = shadowRadius,
                    center = Offset(thumbX, cy + shadowOffsetY),
                )

                // 5. Solid white thumb with crisp profile-accent ring
                drawCircle(
                    color = Color.White,
                    radius = currentThumbR,
                    center = Offset(thumbX, cy),
                )
                val ringWidth = 2.6.dp.toPx()
                drawCircle(
                    color = tokens.accent,
                    radius = (currentThumbR - ringWidth / 2f).coerceAtLeast(1f),
                    center = Offset(thumbX, cy),
                    style = Stroke(width = ringWidth),
                )
            }
        }

        // Quiet end labels under track ends
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 4.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = minLabel,
                style = HoneyTypography.gaugeScale,
                color = tokens.textMuted,
                maxLines = 1,
            )
            Text(
                text = maxLabel,
                style = HoneyTypography.gaugeScale,
                color = tokens.textMuted,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun SectionLabel(text: String) {
    val tokens = LocalHoneyTokens.current
    Text(
        text = text,
        style = HoneyTypography.sectionLabel,
        color = tokens.sectionHeader,
        modifier = Modifier.padding(start = HoneySpacing.xxs)
    )
}

@Composable
private fun ToggleCard(
    title: String,
    subtitle: String,
    icon: ImageVector,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    alwaysShowContent: Boolean = false,
    content: (@Composable ColumnScope.() -> Unit)? = null,
) {
    val tokens = LocalHoneyTokens.current
    Card(
        shape = HoneyShapes.card,
        colors = CardDefaults.cardColors(containerColor = tokens.surface),
        border = tokens.cardBorder,
        elevation = CardDefaults.cardElevation(defaultElevation = 0.dp),
        modifier = modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.5f)
    ) {
        Column(modifier = Modifier.padding(HoneySpacing.md)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Surface(
                    shape = CircleShape,
                    color = tokens.accentContainer,
                    modifier = Modifier.size(40.dp)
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
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(2.dp)
                ) {
                    Text(
                        text = title,
                        style = HoneyTypography.cardTitle,
                        color = tokens.textPrimary,
                    )
                    Text(
                        text = subtitle,
                        style = HoneyTypography.caption,
                        color = tokens.textSecondary
                    )
                }
                Spacer(Modifier.width(HoneySpacing.xs))
                Switch(
                    checked = checked,
                    onCheckedChange = onCheckedChange,
                    enabled = enabled,
                    colors = SwitchDefaults.colors(
                        checkedThumbColor = Color.White,
                        checkedTrackColor = tokens.accent,
                        uncheckedThumbColor = tokens.textMuted,
                        uncheckedTrackColor = tokens.surfaceSubtle,
                        uncheckedBorderColor = tokens.outlineStrong,
                    )
                )
            }
            if (content != null && (checked || alwaysShowContent)) {
                content()
            }
        }
    }
}

@Composable
private fun DeviceInfoCard(
    policyCount: Int,
    enabled: Boolean,
) {
    val tokens = LocalHoneyTokens.current
    Card(
        shape = HoneyShapes.card,
        colors = CardDefaults.cardColors(containerColor = tokens.surface),
        border = tokens.cardBorder,
        elevation = CardDefaults.cardElevation(defaultElevation = 0.dp),
        modifier = Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.65f)
    ) {
        Column(
            modifier = Modifier.padding(HoneySpacing.md),
            verticalArrangement = Arrangement.spacedBy(HoneySpacing.xs)
        ) {
            Text(
                text = "Device info",
                style = HoneyTypography.cardTitle,
                color = tokens.textPrimary,
            )
            InfoLine("Model", "${Build.MANUFACTURER} ${Build.MODEL}")
            InfoLine("Android", "Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})")
            InfoLine("Kernel", System.getProperty("os.version") ?: "Unknown")
            InfoLine("CPU Clusters", if (policyCount > 0) "$policyCount detected policies" else "Dynamic detection")
        }
    }
}

@Composable
private fun InfoLine(label: String, value: String) {
    val tokens = LocalHoneyTokens.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(HoneySpacing.md)
    ) {
        Text(
            text = label,
            style = HoneyTypography.caption,
            color = tokens.textSecondary
        )
        Text(
            text = value,
            style = HoneyTypography.caption.copy(
                fontWeight = FontWeight.Medium,
                fontFeatureSettings = "tnum"
            ),
            color = tokens.textPrimary,
            textAlign = TextAlign.End,
            modifier = Modifier.weight(1f)
        )
    }
}

@Composable
private fun AboutItem(title: String, description: String) {
    val tokens = LocalHoneyTokens.current
    Column(verticalArrangement = Arrangement.spacedBy(HoneySpacing.xxs)) {
        Text(
            text = title,
            style = HoneyTypography.label,
            color = tokens.textPrimary
        )
        Text(
            text = description,
            style = HoneyTypography.caption,
            color = tokens.textSecondary
        )
    }
}

internal fun formatGhz(khz: Long): String =
    String.format(Locale.US, "%.2f", khz / 1_000_000.0)

internal fun readBatteryTelemetry(context: Context): BatteryTelemetry {
    val bm = context.getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
        ?: return BatteryTelemetry()
    val capacity = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY).coerceIn(0, 100)
    val currentUa = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW).toLong()
    val intent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
    val status = intent?.getIntExtra(BatteryManager.EXTRA_STATUS, BatteryManager.BATTERY_STATUS_UNKNOWN)
    val charging = status == BatteryManager.BATTERY_STATUS_CHARGING ||
        status == BatteryManager.BATTERY_STATUS_FULL
    val ma = (abs(currentUa) / 1000L).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
    return BatteryTelemetry(capacity = capacity, currentMa = if (charging) ma else -ma)
}

internal fun readCpuPolicyTelemetry(): CpuTelemetry {
    val root = File("/sys/devices/system/cpu/cpufreq")
    val pattern = Regex("policy\\d+")
    val policies = root.listFiles { file ->
        file.isDirectory && pattern.matches(file.name)
    }?.sortedBy {
        it.name.removePrefix("policy").toIntOrNull() ?: Int.MAX_VALUE
    }.orEmpty()

    val samples = policies.mapNotNull { policy ->
        val cur = readFrequency(policy, "scaling_cur_freq", "cpuinfo_cur_freq")
        val max = readMaximumAvailableFrequency(policy)
        if (cur > 0L && max > 0L) cur to max else null
    }
    if (samples.isEmpty()) return CpuTelemetry()

    val avgCur = samples.map { it.first }.average().toLong()
    val avgMax = samples.map { it.second }.average().toLong()
    return CpuTelemetry(currentKhz = avgCur, maxKhz = avgMax, policyCount = samples.size)
}

private fun readFrequency(dir: File, primary: String, fallback: String): Long {
    val a = runCatching { File(dir, primary).readText().trim().toLong() }.getOrNull()
    if (a != null) return a
    return runCatching { File(dir, fallback).readText().trim().toLong() }.getOrNull() ?: 0L
}

private fun readMaximumAvailableFrequency(dir: File): Long {
    val maxStep = runCatching {
        File(dir, "scaling_available_frequencies")
            .readText()
            .trim()
            .split(Regex("\\s+"))
            .mapNotNull { it.toLongOrNull() }
            .maxOrNull()
    }.getOrNull()
    return maxStep ?: readFrequency(dir, "cpuinfo_max_freq", "scaling_max_freq")
}
