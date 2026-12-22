package battery.honey

import android.Manifest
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
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BatteryChargingFull
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Memory
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.PowerSettingsNew
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.filled.Wallpaper
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import battery.honey.ui.theme.BatteryHoneyTheme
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
import kotlin.math.roundToInt

private val CardCornerShape = RoundedCornerShape(28.dp)
private val SectionSpacing = 16.dp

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

internal data class ProfileVisualTheme(
    val accent: Color,
    val gradient: List<Color>,
)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val prefs = getSharedPreferences("BatteryHoneyPrefs", MODE_PRIVATE)
        setContent {
            BatteryHoneyTheme {
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background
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
    val lifecycleOwner = LocalLifecycleOwner.current

    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                hasPermissions = checkPermissions(context)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    if (hasPermissions) {
        MainScreen(context = context, prefs = prefs)
    } else {
        PermissionScreen(
            context = context,
            onPermissionsUpdated = { hasPermissions = checkPermissions(context) }
        )
    }
}

@Composable
fun PermissionScreen(
    context: Context,
    onPermissionsUpdated: () -> Unit,
) {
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
            .padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center
    ) {
        Surface(
            shape = CircleShape,
            color = MaterialTheme.colorScheme.primaryContainer,
            modifier = Modifier.size(72.dp)
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(
                    imageVector = Icons.Filled.Bolt,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onPrimaryContainer,
                    modifier = Modifier.size(36.dp)
                )
            }
        }
        Spacer(Modifier.height(20.dp))
        Text(
            text = "Welcome to Battery Honey",
            style = MaterialTheme.typography.headlineSmall,
            fontWeight = FontWeight.Bold,
            textAlign = TextAlign.Center
        )
        Spacer(Modifier.height(10.dp))
        Text(
            text = "To provide background optimization and Quick Settings overlays, we need a couple of permissions.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center
        )
        Spacer(Modifier.height(28.dp))

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Button(
                onClick = { notificationLauncher.launch(Manifest.permission.POST_NOTIFICATIONS) },
                enabled = !notifGranted,
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(16.dp)
            ) {
                Icon(
                    imageVector = if (notifGranted) Icons.Filled.CheckCircle else Icons.Filled.Notifications,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp)
                )
                Spacer(Modifier.width(8.dp))
                Text(if (notifGranted) "Notifications granted" else "Allow notifications")
            }
            Spacer(Modifier.height(12.dp))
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
            shape = RoundedCornerShape(16.dp)
        ) {
            Icon(
                imageVector = if (overlayGranted) Icons.Filled.CheckCircle else Icons.Filled.Tune,
                contentDescription = null,
                modifier = Modifier.size(18.dp)
            )
            Spacer(Modifier.width(8.dp))
            Text(if (overlayGranted) "Overlay permission granted" else "Allow Quick Settings overlay")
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

private fun profileVisualTheme(profile: String): ProfileVisualTheme = when (profile) {
    "Powersave" -> ProfileVisualTheme(
        accent = Color(0xFF20C878),
        gradient = listOf(
            Color(0xFF0B7D45),
            Color(0xFF20C878),
            Color(0xFF7DFFB2),
            Color(0xFF00A85A),
            Color(0xFF0B7D45)
        )
    )
    "Responsive" -> ProfileVisualTheme(
        accent = Color(0xFFFF5A36),
        gradient = listOf(
            Color(0xFFFF1744),
            Color(0xFFFF6D00),
            Color(0xFFFFB300),
            Color(0xFFFF3D00),
            Color(0xFFFF1744)
        )
    )
    else -> ProfileVisualTheme(
        accent = Color(0xFF3C8DFF),
        gradient = listOf(
            Color(0xFF1557D6),
            Color(0xFF3C8DFF),
            Color(0xFF57D3FF),
            Color(0xFF006BFF),
            Color(0xFF1557D6)
        )
    )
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

    val theme = profileVisualTheme(selectedProfile)
    val profileAccent by animateColorAsState(
        targetValue = theme.accent,
        animationSpec = tween(durationMillis = 320),
        label = "profileAccent"
    )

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
            batteryTelemetry = bat
            cpuTelemetry = cpu
            delay(1500L)
        }
    }

    LaunchedEffect(isServiceOn) {
        while (true) {
            daemonOnline = withContext(Dispatchers.IO) {
                isServiceOn && RootUtils.isServiceRunning("batteryhoney-bin")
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
                RootUtils.setupBinaries(context)
                RootUtils.writeConfig("mode.txt", if (isIdleOn) "on" else "off")
                RootUtils.writeConfig("power.txt", standbyPowerValue.roundToInt().toString())
                RootUtils.writeConfig("powersave.txt", cpuPowerValue.roundToInt().toString())
                RootUtils.writeConfig(
                    "autocut.txt",
                    if (isAutoCutOn) autoCutValue.roundToInt().toString() else "0"
                )
                RootUtils.writeConfig("bypass.txt", if (isBypassOn) "on" else "off")
                context.startForegroundService(intent)
                delay(400L)
                daemonOnline = RootUtils.isServiceRunning("batteryhoney-bin")
            } else {
                context.stopService(intent)
                RootUtils.stopAllDaemons()
                daemonOnline = false
            }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .statusBarsPadding()
            .padding(horizontal = 18.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.spacedBy(SectionSpacing)
    ) {
        // Banner Header Card
        Card(
            shape = CardCornerShape,
            elevation = CardDefaults.cardElevation(defaultElevation = 4.dp),
            modifier = Modifier
                .fillMaxWidth()
                .height(176.dp)
                .clickable { bannerLauncher.launch("image/*") }
        ) {
            Box(modifier = Modifier.fillMaxSize()) {
                val bannerFile = File("${RootUtils.BANNER_PATH}/default.webp")
                val modelData: Any = if (bannerFile.exists()) {
                    bannerFile
                } else {
                    "file:///android_asset/banner/default.webp"
                }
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
                    modifier = Modifier.fillMaxSize()
                )
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(
                            Brush.verticalGradient(
                                colors = listOf(
                                    Color.Black.copy(alpha = 0.25f),
                                    Color.Black.copy(alpha = 0.72f)
                                )
                            )
                        )
                )
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(18.dp),
                    verticalArrangement = Arrangement.SpaceBetween
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        val statusText = when {
                            !isServiceOn -> "Service inactive"
                            daemonOnline -> "Native controller online"
                            else -> "Controller starting"
                        }
                        Surface(
                            shape = RoundedCornerShape(999.dp),
                            color = Color.Black.copy(alpha = 0.45f),
                            border = BorderStroke(1.dp, profileAccent.copy(alpha = 0.6f))
                        ) {
                            Row(
                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(8.dp)
                                        .clip(CircleShape)
                                        .background(if (daemonOnline) profileAccent else Color(0xFF91A0B3))
                                )
                                Spacer(Modifier.width(8.dp))
                                Text(
                                    text = statusText,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = Color.White,
                                    fontWeight = FontWeight.Medium
                                )
                            }
                        }

                        Surface(
                            shape = CircleShape,
                            color = Color.Black.copy(alpha = 0.38f),
                            modifier = Modifier.size(34.dp)
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Icon(
                                    imageVector = Icons.Filled.Wallpaper,
                                    contentDescription = "Change banner",
                                    tint = Color.White.copy(alpha = 0.9f),
                                    modifier = Modifier.size(16.dp)
                                )
                            }
                        }
                    }

                    Column {
                        Text(
                            text = "Battery Honey",
                            style = MaterialTheme.typography.headlineSmall,
                            color = Color.White,
                            fontWeight = FontWeight.Bold
                        )
                        Text(
                            text = "v8.1 Awaken · Cluster-aware CPU & charging engine",
                            style = MaterialTheme.typography.bodySmall,
                            color = Color.White.copy(alpha = 0.82f)
                        )
                    }
                }
            }
        }

        // Live Battery & CPU Telemetry Gauges
        GaugeCluster(
            battery = batteryTelemetry,
            cpu = cpuTelemetry,
            accent = profileAccent,
            gradient = theme.gradient
        )

        // Master Service Toggle
        ToggleCard(
            title = "Master service",
            subtitle = if (isServiceOn) "System controls are available" else "Enable to unlock optimization controls",
            icon = Icons.Filled.PowerSettingsNew,
            accent = profileAccent,
            checked = isServiceOn,
            onCheckedChange = { setServiceEnabled(it) }
        )

        SectionLabel(text = "SERVICE", accent = profileAccent)

        // Device Optimization Card
        ToggleCard(
            title = "Device optimization",
            subtitle = "Cluster-aware CPU & standby limiter",
            icon = Icons.Filled.Memory,
            accent = profileAccent,
            checked = isIdleOn,
            enabled = isServiceOn,
            alwaysShowContent = true,
            onCheckedChange = { checked ->
                isIdleOn = checked
                prefs.edit().putBoolean("idle_on", checked).apply()
                scope.launch(Dispatchers.IO) {
                    RootUtils.writeConfig("mode.txt", if (checked) "on" else "off")
                }
            }
        ) {
            Spacer(Modifier.height(14.dp))
            Text(
                text = "STANDBY PROFILE",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                letterSpacing = 1.sp
            )
            Spacer(Modifier.height(8.dp))

            val profiles = listOf("Powersave", "Balance", "Responsive")
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                for (profile in profiles) {
                    val isSelected = selectedProfile == profile
                    val pct = profilePercentValue(profile)
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = if (isSelected) profileAccent.copy(alpha = 0.18f)
                        else MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.4f),
                        border = BorderStroke(
                            width = if (isSelected) 1.5.dp else 1.dp,
                            color = if (isSelected) profileAccent else Color.Transparent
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
                                    RootUtils.writeConfig("power.txt", pct.toString())
                                }
                            }
                    ) {
                        Column(
                            modifier = Modifier.padding(vertical = 10.dp, horizontal = 6.dp),
                            horizontalAlignment = Alignment.CenterHorizontally
                        ) {
                            Text(
                                text = profile,
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = if (isSelected) FontWeight.Bold else FontWeight.Medium,
                                color = if (isSelected) profileAccent else MaterialTheme.colorScheme.onSurface
                            )
                            Text(
                                text = "$pct%",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(14.dp))
            SettingValueRow(
                label = "Standby CPU limit (power.txt)",
                value = if (standbyPowerValue.roundToInt() >= 100) "Unrestricted" else "${standbyPowerValue.roundToInt()}%",
                accent = profileAccent
            )
            Spacer(Modifier.height(8.dp))
            GlassSlider(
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
                        RootUtils.writeConfig("power.txt", pct.toString())
                    }
                },
                valueRange = 30f..100f,
                steps = 14,
                accent = profileAccent,
                enabled = isServiceOn
            )

            Spacer(Modifier.height(14.dp))
            SettingValueRow(
                label = "Screen-on CPU limit",
                value = if (cpuPowerValue.roundToInt() >= 100) "Unrestricted" else "${cpuPowerValue.roundToInt()}%",
                accent = profileAccent
            )
            Spacer(Modifier.height(8.dp))
            GlassSlider(
                value = cpuPowerValue,
                onValueChange = { cpuPowerValue = it },
                onValueChangeFinished = {
                    val pct = cpuPowerValue.roundToInt().coerceIn(30, 100)
                    cpuPowerValue = pct.toFloat()
                    prefs.edit().putFloat("cpu_power_val", cpuPowerValue).apply()
                    scope.launch(Dispatchers.IO) {
                        RootUtils.writeConfig("powersave.txt", pct.toString())
                    }
                },
                valueRange = 30f..100f,
                steps = 7,
                accent = profileAccent,
                enabled = isServiceOn
            )
        }

        SectionLabel(text = "CHARGING", accent = profileAccent)

        // Charge Limit Card
        ToggleCard(
            title = "Charge limit",
            subtitle = "Stop charging at a target level",
            icon = Icons.Filled.BatteryChargingFull,
            accent = profileAccent,
            checked = isAutoCutOn,
            enabled = isServiceOn,
            onCheckedChange = { checked ->
                isAutoCutOn = checked
                if (checked && isBypassOn) {
                    isBypassOn = false
                    scope.launch(Dispatchers.IO) { RootUtils.writeConfig("bypass.txt", "off") }
                }
                prefs.edit()
                    .putBoolean("autocut_on", isAutoCutOn)
                    .putBoolean("bypass_on", isBypassOn)
                    .apply()
                scope.launch(Dispatchers.IO) {
                    RootUtils.writeConfig(
                        "autocut.txt",
                        if (checked) autoCutValue.roundToInt().toString() else "0"
                    )
                }
            }
        ) {
            Spacer(Modifier.height(12.dp))
            SettingValueRow(
                label = "Stop charging at",
                value = "${autoCutValue.roundToInt()}%",
                accent = profileAccent
            )
            Spacer(Modifier.height(8.dp))
            GlassSlider(
                value = autoCutValue,
                onValueChange = { autoCutValue = it },
                onValueChangeFinished = {
                    val v = autoCutValue.roundToInt().coerceIn(10, 99)
                    autoCutValue = v.toFloat()
                    prefs.edit().putFloat("autocut_val", autoCutValue).apply()
                    scope.launch(Dispatchers.IO) {
                        RootUtils.writeConfig("autocut.txt", v.toString())
                    }
                },
                valueRange = 10f..99f,
                steps = 89,
                accent = profileAccent,
                enabled = isServiceOn
            )
        }

        // Bypass Charging Card
        ToggleCard(
            title = "Bypass charging",
            subtitle = "Use direct power on supported devices",
            icon = Icons.Filled.Bolt,
            accent = profileAccent,
            checked = isBypassOn,
            enabled = isServiceOn,
            onCheckedChange = { checked ->
                isBypassOn = checked
                if (checked && isAutoCutOn) {
                    isAutoCutOn = false
                    scope.launch(Dispatchers.IO) { RootUtils.writeConfig("autocut.txt", "0") }
                }
                prefs.edit()
                    .putBoolean("bypass_on", isBypassOn)
                    .putBoolean("autocut_on", isAutoCutOn)
                    .apply()
                scope.launch(Dispatchers.IO) {
                    RootUtils.writeConfig("bypass.txt", if (checked) "on" else "off")
                }
            }
        )

        SectionLabel(text = "SYSTEM", accent = profileAccent)

        DeviceInfoCard(
            policyCount = cpuTelemetry.policyCount,
            accent = profileAccent,
            enabled = isServiceOn
        )

        // How it works expandable card
        Card(
            shape = CardCornerShape,
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
            elevation = CardDefaults.cardElevation(defaultElevation = 1.dp),
            modifier = Modifier
                .fillMaxWidth()
                .clickable { aboutExpanded = !aboutExpanded }
        ) {
            Column(modifier = Modifier.padding(16.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(
                        imageVector = Icons.Filled.Info,
                        contentDescription = null,
                        tint = profileAccent,
                        modifier = Modifier.size(20.dp)
                    )
                    Spacer(Modifier.width(12.dp))
                    Text(
                        text = "How it works",
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f)
                    )
                    Icon(
                        imageVector = if (aboutExpanded) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                        contentDescription = "Expand information",
                        tint = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                AnimatedVisibility(visible = aboutExpanded) {
                    Column(
                        modifier = Modifier.padding(top = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp)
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

        Spacer(Modifier.height(16.dp))
    }
}

@Composable
private fun GaugeCluster(
    battery: BatteryTelemetry,
    cpu: CpuTelemetry,
    accent: Color,
    gradient: List<Color>,
) {
    val infiniteTransition = rememberInfiniteTransition(label = "gaugeGradient")
    val rotation by infiniteTransition.animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 7000, easing = LinearEasing),
            repeatMode = RepeatMode.Restart
        ),
        label = "gaugeGradientRotation"
    )

    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        val currentSign = if (battery.currentMa >= 0) "+" else ""
        GaugePod(
            title = "BATTERY",
            progress = battery.capacity / 100f,
            valueText = "${battery.capacity}%",
            subText = "$currentSign${battery.currentMa} mA",
            accent = accent,
            gradient = gradient,
            rotation = rotation,
            modifier = Modifier.weight(1f)
        )
        GaugePod(
            title = "CPU",
            progress = cpu.utilizationPercent / 100f,
            valueText = "${formatGhz(cpu.currentKhz)} GHz",
            subText = if (cpu.policyCount > 0) "${cpu.policyCount} clusters · max ${formatGhz(cpu.maxKhz)}" else "Reading sysfs...",
            accent = accent,
            gradient = gradient,
            rotation = rotation,
            modifier = Modifier.weight(1f)
        )
    }
}

@Composable
private fun GaugePod(
    title: String,
    progress: Float,
    valueText: String,
    subText: String,
    accent: Color,
    gradient: List<Color>,
    rotation: Float,
    modifier: Modifier = Modifier,
) {
    val animatedProgress by animateFloatAsState(
        targetValue = progress.coerceIn(0f, 1f),
        animationSpec = tween(durationMillis = 450),
        label = "gaugeValue"
    )
    Card(
        shape = CardCornerShape,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        elevation = CardDefaults.cardElevation(defaultElevation = 1.dp),
        modifier = modifier
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                letterSpacing = 1.2.sp
            )
            Spacer(Modifier.height(10.dp))
            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier.size(110.dp)
            ) {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val strokeWidth = 10.dp.toPx()
                    val diameter = size.minDimension - strokeWidth
                    val topLeft = Offset(strokeWidth / 2f, strokeWidth / 2f)
                    val arcSize = Size(diameter, diameter)

                    drawArc(
                        color = accent.copy(alpha = 0.14f),
                        startAngle = 135f,
                        sweepAngle = 270f,
                        useCenter = false,
                        topLeft = topLeft,
                        size = arcSize,
                        style = Stroke(width = strokeWidth, cap = StrokeCap.Round)
                    )
                    rotate(degrees = rotation) {
                        drawArc(
                            brush = Brush.sweepGradient(colors = gradient),
                            startAngle = 135f - rotation,
                            sweepAngle = 270f * animatedProgress,
                            useCenter = false,
                            topLeft = topLeft,
                            size = arcSize,
                            style = Stroke(width = strokeWidth, cap = StrokeCap.Round)
                        )
                    }
                }
                Text(
                    text = valueText,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold
                )
            }
            Spacer(Modifier.height(6.dp))
            Text(
                text = subText,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center
            )
        }
    }
}

@Composable
private fun GlassSlider(
    value: Float,
    onValueChange: (Float) -> Unit,
    onValueChangeFinished: () -> Unit,
    valueRange: ClosedFloatingPointRange<Float>,
    steps: Int,
    accent: Color,
    enabled: Boolean,
) {
    val span = (valueRange.endInclusive - valueRange.start).coerceAtLeast(1f)
    val fraction = ((value - valueRange.start) / span).coerceIn(0f, 1f)

    fun snapFromFraction(f: Float): Float {
        val raw = valueRange.start + f.coerceIn(0f, 1f) * span
        return if (steps > 0) {
            val stepSize = span / steps
            (valueRange.start + ((raw - valueRange.start) / stepSize).roundToInt() * stepSize)
                .coerceIn(valueRange.start, valueRange.endInclusive)
        } else {
            raw.coerceIn(valueRange.start, valueRange.endInclusive)
        }
    }

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(34.dp)
            .alpha(if (enabled) 1f else 0.45f)
            .pointerInput(enabled, valueRange, steps) {
                if (!enabled) return@pointerInput
                detectTapGestures { offset ->
                    val next = snapFromFraction(offset.x / size.width.toFloat())
                    onValueChange(next)
                    onValueChangeFinished()
                }
            }
            .pointerInput(enabled, valueRange, steps) {
                if (!enabled) return@pointerInput
                detectHorizontalDragGestures(
                    onDragEnd = { onValueChangeFinished() },
                    onDragCancel = { onValueChangeFinished() }
                ) { change, _ ->
                    change.consume()
                    val next = snapFromFraction(change.position.x / size.width.toFloat())
                    onValueChange(next)
                }
            },
        contentAlignment = Alignment.Center
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            val trackH = 10.dp.toPx()
            val cy = size.height / 2f
            val r = trackH / 2f
            drawLine(
                color = Color(0xFFDDE5F0).copy(alpha = 0.65f),
                start = Offset(r, cy),
                end = Offset(size.width - r, cy),
                strokeWidth = trackH,
                cap = StrokeCap.Round
            )
            val thumbX = r + fraction * (size.width - 2f * r)
            drawLine(
                color = accent,
                start = Offset(r, cy),
                end = Offset(thumbX, cy),
                strokeWidth = trackH,
                cap = StrokeCap.Round
            )
            drawCircle(
                color = Color.White,
                radius = 12.dp.toPx(),
                center = Offset(thumbX, cy)
            )
            drawCircle(
                color = accent,
                radius = 12.dp.toPx(),
                center = Offset(thumbX, cy),
                style = Stroke(width = 2.5.dp.toPx())
            )
        }
    }
}

@Composable
private fun SectionLabel(text: String, accent: Color) {
    Text(
        text = text,
        style = MaterialTheme.typography.labelMedium,
        fontWeight = FontWeight.Bold,
        color = accent,
        letterSpacing = 1.4.sp,
        modifier = Modifier.padding(start = 6.dp, top = 4.dp)
    )
}

@Composable
private fun SettingValueRow(label: String, value: String, accent: Color) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Surface(
            shape = RoundedCornerShape(10.dp),
            color = accent.copy(alpha = 0.14f)
        ) {
            Text(
                text = value,
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.Bold,
                color = accent,
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp)
            )
        }
    }
}

@Composable
private fun ToggleCard(
    title: String,
    subtitle: String,
    icon: ImageVector,
    accent: Color,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    alwaysShowContent: Boolean = false,
    content: (@Composable ColumnScope.() -> Unit)? = null,
) {
    Card(
        shape = CardCornerShape,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        elevation = CardDefaults.cardElevation(defaultElevation = 1.dp),
        modifier = modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.5f)
    ) {
        Column(modifier = Modifier.padding(18.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Surface(
                    shape = CircleShape,
                    color = accent.copy(alpha = 0.15f),
                    modifier = Modifier.size(42.dp)
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            imageVector = icon,
                            contentDescription = null,
                            tint = accent,
                            modifier = Modifier.size(22.dp)
                        )
                    }
                }
                Spacer(Modifier.width(14.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.titleMedium,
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
            if (content != null && (checked || alwaysShowContent)) {
                content()
            }
        }
    }
}

@Composable
private fun DeviceInfoCard(
    policyCount: Int,
    accent: Color,
    enabled: Boolean,
) {
    Card(
        shape = CardCornerShape,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        elevation = CardDefaults.cardElevation(defaultElevation = 1.dp),
        modifier = Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.65f)
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Text(
                text = "Device info",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                color = accent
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
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Text(
            text = value,
            style = MaterialTheme.typography.bodySmall,
            fontWeight = FontWeight.Medium
        )
    }
}

@Composable
private fun AboutItem(title: String, description: String) {
    Column {
        Text(
            text = title,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold
        )
        Text(
            text = description,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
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
