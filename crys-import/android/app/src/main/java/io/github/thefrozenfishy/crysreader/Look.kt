package io.github.thefrozenfishy.crysreader

import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.util.TypedValue
import android.view.Gravity
import android.widget.Button
import android.widget.CompoundButton
import android.widget.TextView

/**
 * The Exedra Toolbox look (dmg-calc `style.css`): dark gray panels, gold accent, cream text,
 * rounded corners. Follows the phone's dark/light setting; light is the same idea on cream.
 */
class Palette(val dark: Boolean) {
    val bg = if (dark) Color.rgb(0x1f, 0x1f, 0x1f) else Color.rgb(0xf6, 0xf1, 0xe7)
    val panel = if (dark) Color.rgb(28, 28, 28) else Color.WHITE
    val overlay = if (dark) Color.argb(240, 28, 28, 28) else Color.argb(245, 255, 252, 245)
    val text = if (dark) Color.rgb(0xf8, 0xee, 0xd7) else Color.rgb(0x2b, 0x24, 0x18)
    val muted = if (dark) Color.rgb(0xc8, 0xb9, 0x9b) else Color.rgb(0x75, 0x68, 0x4f)
    val accent = if (dark) Color.rgb(0xf6, 0xd4, 0x85) else Color.rgb(0xa8, 0x7a, 0x2a)
    val accentStrong = if (dark) Color.rgb(0xd4, 0xa8, 0x5c) else Color.rgb(0x8a, 0x62, 0x20)
    val border = if (dark) Color.argb(36, 246, 214, 130) else Color.argb(70, 168, 122, 42)
    val borderStrong = if (dark) Color.argb(72, 246, 214, 130) else Color.argb(120, 168, 122, 42)
    val buttonFill = if (dark) Color.argb(20, 255, 255, 255) else Color.argb(14, 0, 0, 0)
    val buttonStroke = if (dark) Color.argb(20, 255, 255, 255) else Color.argb(26, 0, 0, 0)
    val accentFill = if (dark) Color.argb(30, 246, 212, 133) else Color.argb(36, 212, 168, 92)
    val pressed = if (dark) Color.argb(46, 246, 212, 133) else Color.argb(46, 168, 122, 42)
    val danger = if (dark) Color.rgb(0xff, 0x9b, 0x8f) else Color.rgb(0xc0, 0x3a, 0x2b)
    val success = if (dark) Color.rgb(0x79, 0xd5, 0xaa) else Color.rgb(0x1f, 0x8a, 0x5a)
}

object Look {
    fun palette(ctx: Context): Palette =
        Palette((ctx.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES)

    fun dp(ctx: Context, v: Int): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), ctx.resources.displayMetrics).toInt()

    fun rounded(ctx: Context, fill: Int, radiusDp: Int, stroke: Int = Color.TRANSPARENT, strokeDp: Int = 1) =
        GradientDrawable().apply {
            cornerRadius = dp(ctx, radiusDp).toFloat()
            setColor(fill)
            if (stroke != Color.TRANSPARENT) setStroke(dp(ctx, strokeDp), stroke)
        }

    fun oval(ctx: Context, fill: Int, stroke: Int, strokeDp: Int = 2) = GradientDrawable().apply {
        shape = GradientDrawable.OVAL
        setColor(fill)
        setStroke(dp(ctx, strokeDp), stroke)
    }

    /** Rounded button; [accent] = the gold "main action" style. */
    fun button(ctx: Context, p: Palette, label: String, accent: Boolean = false, small: Boolean = false, onClick: () -> Unit) =
        Button(ctx).apply {
            text = label
            isAllCaps = false
            stateListAnimator = null
            setTextSize(TypedValue.COMPLEX_UNIT_SP, if (small) 12f else 14f)
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(if (accent) p.accent else p.text)
            minHeight = 0
            minimumHeight = 0
            minWidth = 0
            minimumWidth = 0
            val h = if (small) 6 else 10
            val w = if (small) 12 else 18
            setPadding(dp(ctx, w), dp(ctx, h), dp(ctx, w), dp(ctx, h))
            val shape = rounded(
                ctx,
                if (accent) p.accentFill else p.buttonFill,
                14,
                if (accent) p.borderStrong else p.buttonStroke,
            )
            background = RippleDrawable(ColorStateList.valueOf(p.pressed), shape, null)
            gravity = Gravity.CENTER
            setOnClickListener { onClick() }
        }

    fun text(ctx: Context, p: Palette, t: String, sp: Float = 14f, color: Int = p.text, bold: Boolean = false) =
        TextView(ctx).apply {
            text = t
            setTextSize(TypedValue.COMPLEX_UNIT_SP, sp)
            setTextColor(color)
            if (bold) setTypeface(typeface, Typeface.BOLD)
        }

    /** Radio buttons / checkboxes in the palette's colours. */
    fun tint(p: Palette, b: CompoundButton) {
        b.buttonTintList = ColorStateList.valueOf(p.accent)
        b.setTextColor(p.text)
    }
}
