package battery.honey.ui.theme

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Strict 8dp spacing grid (4dp half-step only for tight micro-spacing).
 * One screen margin, one card padding, one intra-section card gap, one section break.
 */
object HoneySpacing {
    val xxs: Dp = 4.dp    // tight title/subtitle, badge vertical padding
    val xs: Dp = 8.dp     // 1x grid: label-to-control, segment gap, section-header-to-card
    val sm: Dp = 12.dp    // 1.5x grid: sibling card gap, icon-to-text gap
    val md: Dp = 16.dp    // 2x grid: uniform card padding & screen horizontal/top margin
    val lg: Dp = 24.dp    // 3x grid: section break gap & bottom scroll clearance
}

/**
 * Unified corner radius system: one card corner radius across the entire app.
 */
object HoneyShapes {
    val cardRadius: Dp = 20.dp
    val card = RoundedCornerShape(cardRadius)
    val control = RoundedCornerShape(12.dp)
    val pill = RoundedCornerShape(999.dp)
}

/**
 * Six-role semantic type scale — no ad-hoc font sizes anywhere in UI components.
 */
object HoneyTypography {
    val heroTitle = TextStyle(
        fontSize = 22.sp,
        lineHeight = 28.sp,
        fontWeight = FontWeight.Bold,
        letterSpacing = (-0.3).sp,
    )
    val sectionLabel = TextStyle(
        fontSize = 11.sp,
        lineHeight = 14.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = 1.2.sp,
    )
    val cardTitle = TextStyle(
        fontSize = 16.sp,
        lineHeight = 22.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.1).sp,
    )
    val label = TextStyle(
        fontSize = 14.sp,
        lineHeight = 20.sp,
        fontWeight = FontWeight.Medium,
        letterSpacing = 0.sp,
    )
    val value = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontSize = 14.sp,
        lineHeight = 20.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = 0.sp,
        fontFeatureSettings = "tnum",
    )
    val gaugeNumber = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontSize = 23.sp,
        lineHeight = 26.sp,
        fontWeight = FontWeight.Bold,
        letterSpacing = (-0.4).sp,
        fontFeatureSettings = "tnum",
    )
    val gaugeUnit = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontSize = 11.sp,
        lineHeight = 14.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = 0.2.sp,
    )
    val gaugeScale = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontSize = 10.sp,
        lineHeight = 12.sp,
        fontWeight = FontWeight.Medium,
        letterSpacing = 0.sp,
        fontFeatureSettings = "tnum",
    )
    val caption = TextStyle(
        fontSize = 12.sp,
        lineHeight = 16.sp,
        fontWeight = FontWeight.Normal,
        letterSpacing = 0.1.sp,
    )
}

enum class PowerProfile(val key: String) {
    Powersave("Powersave"),
    Balance("Balance"),
    Responsive("Responsive");

    companion object {
        fun fromKey(key: String?): PowerProfile = when (key) {
            Powersave.key -> Powersave
            Responsive.key -> Responsive
            else -> Balance
        }
    }
}

@Immutable
data class HoneySurfaceTokens(
    val isDark: Boolean,
    val canvas: Color,
    val surface: Color,
    val surfaceSubtle: Color,
    val outline: Color,
    val outlineStrong: Color,
    val textPrimary: Color,
    val textSecondary: Color,
    val textMuted: Color,
    val warning: Color,
    val danger: Color,
    val neutralDot: Color,
)

@Immutable
data class HoneyAccentTokens(
    val accent: Color,
    val accentSecondary: Color,
    val accentContainer: Color,
    val onAccentContainer: Color,
    val accentBorder: Color,
    val gaugeGradient: List<Color>,
)

@Immutable
data class HoneyTokens(
    val isDark: Boolean,
    val profile: PowerProfile,
    // Surfaces & ink (driven strictly by dark mode)
    val canvas: Color,
    val surface: Color,
    val surfaceSubtle: Color,
    val outline: Color,
    val outlineStrong: Color,
    val textPrimary: Color,
    val textSecondary: Color,
    val textMuted: Color,
    val warning: Color,
    val danger: Color,
    val neutralDot: Color,
    // Profile accent tokens (driven strictly by active power profile + light/dark legibility)
    val accent: Color,
    val accentSecondary: Color,
    val accentContainer: Color,
    val onAccentContainer: Color,
    val accentBorder: Color,
    val sectionHeader: Color,
    val gaugeGradient: List<Color>,
) {
    val cardBorder: BorderStroke
        get() = BorderStroke(1.dp, outline)
}

internal val LightSurfaceTokens = HoneySurfaceTokens(
    isDark = false,
    canvas = Color(0xFFF3F5F8),
    surface = Color(0xFFFFFFFF),
    surfaceSubtle = Color(0xFFEEF1F6),
    outline = Color(0xFFE2E7EE),
    outlineStrong = Color(0xFFCFD6E0),
    textPrimary = Color(0xFF11161F),
    textSecondary = Color(0xFF525D6E),
    textMuted = Color(0xFF6E798A),
    warning = Color(0xFFD97706),
    danger = Color(0xFFDC2626),
    neutralDot = Color(0xFF8B96A6),
)

internal val DarkSurfaceTokens = HoneySurfaceTokens(
    isDark = true,
    canvas = Color(0xFF0E1115),
    surface = Color(0xFF171B21),
    surfaceSubtle = Color(0xFF212730),
    outline = Color(0xFF28303B),
    outlineStrong = Color(0xFF343D4B),
    textPrimary = Color(0xFFF0F3F7),
    textSecondary = Color(0xFF9BA5B4),
    textMuted = Color(0xFF7D8899),
    warning = Color(0xFFF59E0B),
    danger = Color(0xFFF87171),
    neutralDot = Color(0xFF8B96A6),
)

internal fun accentTokensFor(profile: PowerProfile, isDark: Boolean): HoneyAccentTokens = when (profile) {
    PowerProfile.Powersave -> if (isDark) {
        HoneyAccentTokens(
            accent = Color(0xFF26C97E),
            accentSecondary = Color(0xFF52DF9D),
            accentContainer = Color(0xFF26C97E).copy(alpha = 0.16f),
            onAccentContainer = Color(0xFF6BE8AE),
            accentBorder = Color(0xFF26C97E).copy(alpha = 0.58f),
            gaugeGradient = listOf(
                Color(0xFF149157),
                Color(0xFF26C97E),
                Color(0xFF5CE3A4),
                Color(0xFF1EB06D),
                Color(0xFF149157),
            ),
        )
    } else {
        HoneyAccentTokens(
            accent = Color(0xFF169C60),
            accentSecondary = Color(0xFF28C27C),
            accentContainer = Color(0xFF169C60).copy(alpha = 0.12f),
            onAccentContainer = Color(0xFF0E7A4A),
            accentBorder = Color(0xFF169C60).copy(alpha = 0.55f),
            gaugeGradient = listOf(
                Color(0xFF0E7A4A),
                Color(0xFF169C60),
                Color(0xFF34D089),
                Color(0xFF138D56),
                Color(0xFF0E7A4A),
            ),
        )
    }

    PowerProfile.Balance -> if (isDark) {
        HoneyAccentTokens(
            accent = Color(0xFF4B91FF),
            accentSecondary = Color(0xFF7DB2FF),
            accentContainer = Color(0xFF4B91FF).copy(alpha = 0.16f),
            onAccentContainer = Color(0xFF91C1FF),
            accentBorder = Color(0xFF4B91FF).copy(alpha = 0.58f),
            gaugeGradient = listOf(
                Color(0xFF2563EB),
                Color(0xFF4B91FF),
                Color(0xFF7DB2FF),
                Color(0xFF3B82F6),
                Color(0xFF2563EB),
            ),
        )
    } else {
        HoneyAccentTokens(
            accent = Color(0xFF2570E8),
            accentSecondary = Color(0xFF5294FF),
            accentContainer = Color(0xFF2570E8).copy(alpha = 0.12f),
            onAccentContainer = Color(0xFF1A54B8),
            accentBorder = Color(0xFF2570E8).copy(alpha = 0.55f),
            gaugeGradient = listOf(
                Color(0xFF1A54B8),
                Color(0xFF2570E8),
                Color(0xFF5294FF),
                Color(0xFF1F63D1),
                Color(0xFF1A54B8),
            ),
        )
    }

    PowerProfile.Responsive -> if (isDark) {
        HoneyAccentTokens(
            accent = Color(0xFFFF6342),
            accentSecondary = Color(0xFFFF915E),
            accentContainer = Color(0xFFFF6342).copy(alpha = 0.16f),
            onAccentContainer = Color(0xFFFFA087),
            accentBorder = Color(0xFFFF6342).copy(alpha = 0.58f),
            gaugeGradient = listOf(
                Color(0xFFE03E26),
                Color(0xFFFF6342),
                Color(0xFFFF9A5C),
                Color(0xFFF25232),
                Color(0xFFE03E26),
            ),
        )
    } else {
        HoneyAccentTokens(
            accent = Color(0xFFE54D2E),
            accentSecondary = Color(0xFFF97A3E),
            accentContainer = Color(0xFFE54D2E).copy(alpha = 0.12f),
            onAccentContainer = Color(0xFFBD3A1E),
            accentBorder = Color(0xFFE54D2E).copy(alpha = 0.55f),
            gaugeGradient = listOf(
                Color(0xFFC2381C),
                Color(0xFFE54D2E),
                Color(0xFFF98245),
                Color(0xFFD94426),
                Color(0xFFC2381C),
            ),
        )
    }
}

@Composable
fun rememberHoneyTokens(
    profile: PowerProfile,
    isDark: Boolean,
): HoneyTokens {
    val surfaces = if (isDark) DarkSurfaceTokens else LightSurfaceTokens
    val targetAccent = accentTokensFor(profile, isDark)
    val animSpec = tween<Color>(durationMillis = 260)

    val accent = animateColorAsState(targetAccent.accent, animSpec, label = "tokenAccent").value
    val accentSecondary = animateColorAsState(targetAccent.accentSecondary, animSpec, label = "tokenAccentSecondary").value
    val accentContainer = animateColorAsState(targetAccent.accentContainer, animSpec, label = "tokenAccentContainer").value
    val onAccentContainer = animateColorAsState(targetAccent.onAccentContainer, animSpec, label = "tokenOnAccentContainer").value
    val accentBorder = animateColorAsState(targetAccent.accentBorder, animSpec, label = "tokenAccentBorder").value
    val sectionHeader = animateColorAsState(
        targetValue = lerp(surfaces.textMuted, targetAccent.accent, 0.18f),
        animationSpec = animSpec,
        label = "tokenSectionHeader",
    ).value

    return HoneyTokens(
        isDark = isDark,
        profile = profile,
        canvas = surfaces.canvas,
        surface = surfaces.surface,
        surfaceSubtle = surfaces.surfaceSubtle,
        outline = surfaces.outline,
        outlineStrong = surfaces.outlineStrong,
        textPrimary = surfaces.textPrimary,
        textSecondary = surfaces.textSecondary,
        textMuted = surfaces.textMuted,
        warning = surfaces.warning,
        danger = surfaces.danger,
        neutralDot = surfaces.neutralDot,
        accent = accent,
        accentSecondary = accentSecondary,
        accentContainer = accentContainer,
        onAccentContainer = onAccentContainer,
        accentBorder = accentBorder,
        sectionHeader = sectionHeader,
        gaugeGradient = targetAccent.gaugeGradient,
    )
}

val LocalHoneyTokens = staticCompositionLocalOf {
    val surfaces = LightSurfaceTokens
    val accent = accentTokensFor(PowerProfile.Balance, isDark = false)
    HoneyTokens(
        isDark = false,
        profile = PowerProfile.Balance,
        canvas = surfaces.canvas,
        surface = surfaces.surface,
        surfaceSubtle = surfaces.surfaceSubtle,
        outline = surfaces.outline,
        outlineStrong = surfaces.outlineStrong,
        textPrimary = surfaces.textPrimary,
        textSecondary = surfaces.textSecondary,
        textMuted = surfaces.textMuted,
        warning = surfaces.warning,
        danger = surfaces.danger,
        neutralDot = surfaces.neutralDot,
        accent = accent.accent,
        accentSecondary = accent.accentSecondary,
        accentContainer = accent.accentContainer,
        onAccentContainer = accent.onAccentContainer,
        accentBorder = accent.accentBorder,
        sectionHeader = lerp(surfaces.textMuted, accent.accent, 0.18f),
        gaugeGradient = accent.gaugeGradient,
    )
}
