package com.coucou.android

import com.coucou.android.core.CustomTheme
import com.coucou.android.core.KeyValueStore
import com.coucou.android.core.Palette
import com.coucou.android.core.ThemeChoice
import com.coucou.android.core.ThemePolicy
import com.coucou.android.core.Tokens
import com.coucou.android.core.UserSettings
import java.io.ByteArrayInputStream
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The imported theme file: what is accepted, what is refused, what is derived, and that it is wired into the app. */
class CustomThemeTest {
    private val midnight = """{"name": "Midnight", "background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF"}"""
    private fun c(a: Long, b: Long) = Palette.contrast(a, b)
    private fun src(path: String) = File("src/main/kotlin/com/coucou/android/$path").readText()

    @Test fun threeColoursMakeAFullTheme() {
        val t = CustomTheme.parse(midnight)!!
        assertEquals("Midnight", t.name)
        assertEquals(0xFF0B0F1AL, t.tokens.bg)
        assertEquals(0xFFE6EAF5L, t.tokens.text)
        assertEquals(0xFF7AA2FFL, t.tokens.primaryButton)
        assertEquals(0xFF7AA2FFL, t.palette.accent)
        assertTrue("a dark background gives the dark set", t.tokens.isDark)
        assertEquals(t.tokens.bg, t.palette.background)
        // The state colours and the diff colours come from the dark set, not from the file.
        assertEquals(Tokens.DARK.online, t.tokens.online)
        assertEquals(Tokens.DARK.diffAdded, t.tokens.diffAdded)
    }

    @Test fun aLightBackgroundGivesTheLightSetAndDarkCanBeForced() {
        val light = CustomTheme.parse("""{"background": "#FAF3E0", "text": "#2B2118", "accent": "#B5470F"}""")!!
        assertFalse(light.tokens.isDark)
        assertEquals("Custom", light.name)
        assertEquals(Tokens.LIGHT.danger, light.tokens.danger)
        // "dark": true wins over the lightness of the background (a mid-grey page, say).
        val forced = CustomTheme.parse("""{"background": "#808080", "text": "#000000", "accent": "#112233", "dark": true}""")!!
        assertTrue(forced.tokens.isDark)
    }

    @Test fun optionalColoursAreTaken() {
        val t = CustomTheme.parse(
            """{"background": "#000000", "text": "#FFFFFF", "accent": "#00FF00", "surface": "#111111", "line": "#222222", "textDim": "#BBBBBB", "onAccent": "#000000", "danger": "#FF6666"}""",
        )!!
        assertEquals(0xFF000000L, t.tokens.bg)
        assertEquals(0xFFFFFFFFL, t.tokens.text)
        assertEquals(0xFF00FF00L, t.tokens.primaryButton)
        assertEquals(0xFF111111L, t.tokens.panel)
        assertEquals(0xFF222222L, t.tokens.line)
        assertEquals(0xFFBBBBBBL, t.tokens.textDim)
        assertEquals(0xFF000000L, t.tokens.onPrimaryButton)
        assertEquals(0xFFFF6666L, t.tokens.danger)
    }

    @Test fun colourFormatsAreRrggbbAndAarrggbbOnly() {
        fun bg(v: String) = CustomTheme.parse("""{"background": "$v", "text": "#FFFFFF", "accent": "#7AA2FF"}""")
        assertEquals(0xFF0B0F1AL, bg("#0B0F1A")!!.tokens.bg)
        assertEquals(0xFF0B0F1AL, bg("#0b0f1a")!!.tokens.bg)
        assertEquals("opaque #AARRGGBB", 0xFF0B0F1AL, bg("#FF0B0F1A")!!.tokens.bg)
        for (v in listOf("#000", "#0008", "0B0F1A", "#0B0F1", "#0B0F1A0", "#GG0F1A", " #0B0F1A", "#0B0F1A ", "rgb(11,15,26)", "black", "#-B0F1A", "0x0B0F1A", "#٠٠٠٠٠٠"))
            assertNull("accepted background $v", bg(v))
        // A see-through colour has no contrast to check, so any alpha but FF is refused.
        assertNull(bg("#800B0F1A"))
        assertNull(bg("#000B0F1A"))
    }

    @Test fun aFileIsOneObjectAndNothingElse() {
        val ok = """{"background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF"}"""
        assertNotNull(CustomTheme.parse("\n  $ok \n"))
        for (bad in listOf("$ok garbage", "$ok $ok", "$ok;", "[$ok]", "\"$ok\"", "// x\n$ok x"))
            assertNull("accepted: $bad", CustomTheme.parse(bad))
    }

    @Test fun unknownFieldsAreIgnoredAndNothingIsFollowed() {
        val t = CustomTheme.parse(
            """{"background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF", "icon": "https://example.com/x.png", "script": "alert(1)",
               "extends": {"url": "file:///etc/passwd"}, "fonts": ["a", "b"], "n": 12, "x": null}""",
        )!!
        assertEquals(0xFF0B0F1AL, t.tokens.bg)
        // Nothing in the parser can reach the network or the disk: no URL or file API at all.
        val src = src("core/CustomTheme.kt")
        for (w in listOf("java.net", "URL(", "Uri", "HttpURLConnection", "File(", "Runtime", "eval", "Class.forName", "ClassLoader"))
            assertFalse("CustomTheme.kt mentions $w", src.lines().filter { !it.trimStart().startsWith("*") && !it.trimStart().startsWith("//") }.any { it.contains(w) })
    }

    @Test fun deepNestingInAnUnknownFieldNeverThrows() {
        val deep = "[".repeat(3000) + "]".repeat(3000)
        CustomTheme.parse("""{"background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF", "x": $deep}""") // null or a theme, but no exception
        CustomTheme.parse("{".repeat(3000))
        CustomTheme.parse("[".repeat(4000))
    }

    @Test fun theSizeLimitIsInBytesNotCharacters() {
        val pad = "é".repeat(2100) // 2100 characters, 4200 bytes
        val json = """{"background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF", "note": "$pad"}"""
        assertTrue(json.length < CustomTheme.MAX_BYTES && json.toByteArray().size > CustomTheme.MAX_BYTES)
        assertNull(CustomTheme.parse(json))
    }

    @Test fun theLabelOnTheAccentButtonStaysReadable() {
        for (accent in listOf("#FFFFFF", "#000000", "#7AA2FF", "#B5470F", "#FFD400", "#123456")) {
            val t = CustomTheme.parse("""{"background": "#0B0F1A", "text": "#E6EAF5", "accent": "$accent"}""")!!
            assertTrue("label on $accent", c(t.tokens.onPrimaryButton, t.tokens.primaryButton) >= 4.5)
        }
    }

    @Test fun textThatCannotBeReadIsRefused() {
        assertNull(CustomTheme.parse("""{"background": "#808080", "text": "#8A8A8A", "accent": "#7AA2FF"}"""))
        assertNull(CustomTheme.parse("""{"background": "#FFFFFF", "text": "#FFFFFF", "accent": "#7AA2FF"}"""))
    }

    @Test fun badFilesAreRefusedWithoutThrowing() {
        val bad = listOf(
            null, "", "   ", "not json", "[]", "{}", "{\"background\": \"#000000\"}",
            """{"background": "#000000", "text": "#FFFFFF"}""", // no accent
            """{"background": "000000", "text": "#FFFFFF", "accent": "#7AA2FF"}""", // no #
            """{"background": "#00000", "text": "#FFFFFF", "accent": "#7AA2FF"}""", // 5 digits
            """{"background": "#0000000", "text": "#FFFFFF", "accent": "#7AA2FF"}""",
            """{"background": "#00000080", "text": "#FFFFFF", "accent": "#7AA2FF"}""", // alpha is not accepted
            """{"background": "#GGGGGG", "text": "#FFFFFF", "accent": "#7AA2FF"}""",
            """{"background": 0, "text": "#FFFFFF", "accent": "#7AA2FF"}""",
            """{"background": "#000000", "text": "#FFFFFF", "accent": "#7AA2FF", "dark": "yes"}""",
            """{"background": "#000000", "text": "#FFFFFF", "accent": "#7AA2FF", "surface": "blue"}""", // a wrong optional key refuses the file
            "x".repeat(CustomTheme.MAX_BYTES + 1),
        )
        for (b in bad) assertNull("accepted: $b", CustomTheme.parse(b))
    }

    @Test fun theNameIsTrimmedCutAndCleaned() {
        val long = "N".repeat(100)
        val t = CustomTheme.parse("""{"name": "  Ocean\u0007 ", "background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF"}""")!!
        assertEquals("Ocean", t.name)
        assertEquals(40, CustomTheme.parse("""{"name": "$long", "background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF"}""")!!.name.length)
        assertEquals("Custom", CustomTheme.parse("""{"name": 5, "background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF"}""")!!.name)
        // A right-to-left override and zero-width characters are dropped; a cut never leaves half of an emoji.
        assertEquals("Evil", CustomTheme.parse("""{"name": "\u202EEv\u200Bil\u2066", "background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF"}""")!!.name)
        val emoji = "N".repeat(39) + "\uD83D\uDE00"
        assertEquals("N".repeat(39), CustomTheme.parse("""{"name": "$emoji", "background": "#0B0F1A", "text": "#E6EAF5", "accent": "#7AA2FF"}""")!!.name)
        assertEquals("Midnight", CustomTheme.nameOf(midnight))
        assertNull(CustomTheme.nameOf("nope"))
    }

    @Test fun aFileIsReadOnlyIfItIsSmallUtf8Text() {
        assertEquals(midnight, CustomTheme.readLimited(ByteArrayInputStream(midnight.toByteArray())))
        assertEquals("{}", CustomTheme.readLimited(ByteArrayInputStream("﻿{}".toByteArray())))
        assertNull("too big", CustomTheme.readLimited(ByteArrayInputStream(ByteArray(CustomTheme.MAX_BYTES + 1) { 'a'.code.toByte() })))
        assertNotNull("exactly the limit", CustomTheme.readLimited(ByteArrayInputStream(ByteArray(CustomTheme.MAX_BYTES) { 'a'.code.toByte() })))
        assertNull("not UTF-8", CustomTheme.readLimited(ByteArrayInputStream(byteArrayOf(0xFF.toByte(), 0xFE.toByte(), 0x00, 0x7B))))
    }

    @Test fun theChoiceFallsBackToTheSystemWhenThereIsNoUsableFile() {
        assertEquals(ThemeChoice.CUSTOM, ThemeChoice.parse("custom"))
        assertNotNull(ThemePolicy.custom(ThemeChoice.CUSTOM, midnight))
        assertNull("only when the choice is custom", ThemePolicy.custom(ThemeChoice.DARK, midnight))
        assertNull("no file", ThemePolicy.custom(ThemeChoice.CUSTOM, ""))
        assertNull("broken file", ThemePolicy.custom(ThemeChoice.CUSTOM, "{"))
        assertTrue(ThemePolicy.dark(ThemeChoice.CUSTOM, systemDark = true))
        assertFalse(ThemePolicy.dark(ThemeChoice.CUSTOM, systemDark = false))
    }

    @Test fun theFileIsKeptInTheSettingsAndABrokenOneIsDropped() {
        val m = mutableMapOf<String, Any>()
        val store = object : KeyValueStore {
            override fun getBoolean(key: String, default: Boolean) = m[key] as? Boolean ?: default
            override fun getInt(key: String, default: Int) = m[key] as? Int ?: default
            override fun getFloat(key: String, default: Float) = m[key] as? Float ?: default
            override fun getString(key: String, default: String) = m[key] as? String ?: default
            override fun put(key: String, value: Any) { m[key] = value }
        }
        assertEquals("", UserSettings().customTheme)
        UserSettings.save(store, UserSettings(theme = ThemeChoice.CUSTOM, customTheme = midnight))
        val back = UserSettings.load(store)
        assertEquals(ThemeChoice.CUSTOM, back.theme)
        assertEquals(midnight, back.customTheme)
        // Garbage in the store (an older or damaged file) is not kept.
        m["custom_theme"] = "{broken"
        assertEquals("", UserSettings.load(store).customTheme)
        UserSettings.save(store, UserSettings(customTheme = "{broken"))
        assertEquals("", m["custom_theme"])
    }

    @Test fun theThemeIsAppliedAndSettingsOffersTheImport() {
        val theme = src("ui/Theme.kt")
        assertTrue(theme.contains("ThemePolicy.custom(theme, customTheme)") && theme.contains("custom?.tokens") && theme.contains("custom?.palette"))
        assertTrue("the phone's colours do not cover an imported theme", theme.contains("custom == null && dynamic"))
        assertTrue(src("app/TeamConfigActivity.kt").contains("model.settings.customTheme"))
        val s = src("ui/SettingsScreens.kt")
        assertTrue(s.contains("ActivityResultContracts.OpenDocument()") && s.contains("CustomTheme.readLimited") && s.contains("CustomTheme.parse(text)"))
        for (id in listOf("settings_custom_theme", "settings_custom_theme_hint", "theme_custom_use", "theme_custom_remove", "theme_import_failed")) {
            assertTrue(id, s.contains("R.string.$id"))
            assertTrue("$id in English", File("src/main/res/values/strings.xml").readText().contains("name=\"$id\""))
        }
    }
}
