package io.straiko.aida67

import android.Manifest
import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.text.Editable
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.google.android.material.button.MaterialButton
import com.google.android.material.chip.Chip
import com.google.android.material.chip.ChipGroup
import com.google.android.material.materialswitch.MaterialSwitch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/**
 * Single-screen classic monochrome Comet client for AIDA67 Android with colored circular
 * country flags. Primary actions (connect, active country, RU bypass toggle, share, full
 * searchable location list) sit on ONE screen; Bypass & Logs open cleanly from the top bar.
 */
class MainActivity : AppCompatActivity() {

    private enum class Screen { HOME, BYPASS, LOGS }

    private var currentScreen: Screen = Screen.HOME
    private var appState: JSONObject = JSONObject()
    private var installedApps: List<InstalledAppItem> = emptyList()
    private var appsFilter: String = "all"
    private var appSearchQuery: String = ""
    private var serverSearchQuery: String = ""
    private var showImportDrawer: Boolean = false
    private val collapsedSubIds = mutableSetOf<String>()
    private var isPinging: Boolean = false
    private var pingCooldownLeftSec: Int = 0

    private lateinit var headerHost: LinearLayout
    private lateinit var contentHost: LinearLayout
    private var powerDial: PowerDialView? = null
    private var statusBadge: TextView? = null
    private var pingBtnRef: MaterialButton? = null
    private var speedLabel: TextView? = null
    private var trafficLabel: TextView? = null
    private var uptimeLabel: TextView? = null
    private var logsTextView: TextView? = null
    private var appsAdapter: AppsAdapter? = null
    private var locationsContainer: LinearLayout? = null

    private val vpnPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        if (result.resultCode == Activity.RESULT_OK) {
            startVpnService()
        } else {
            toast("Разрешение VPN отклонено")
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val initRes = JSONObject(
            NativeBridge.nativeInit(filesDir.absolutePath, applicationInfo.nativeLibraryDir)
        )
        appState = initRes.optJSONObject("data") ?: JSONObject()
        showImportDrawer = (appState.optJSONArray("profiles")?.length() ?: 0) == 0

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 6701)
            }
        }

        buildRootLayout()
        renderScreen(Screen.HOME)
        handleIncomingIntent(intent)
        loadInstalledAppsAsync()
        startTelemetryPolling()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        val data = intent?.data ?: return
        val uri = data.toString()
        if (uri.startsWith("aida67://") || uri.startsWith("happ://")) {
            toast("Импорт подписки из ссылки…")
            importRaw(uri)
        }
    }

    private fun buildRootLayout() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(c(R.color.bg_root))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        headerHost = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.parseColor("#09090B"))
            setPadding(dp(16), dp(12), dp(16), dp(12))
        }
        root.addView(headerHost)

        root.addView(View(this).apply {
            setBackgroundColor(c(R.color.border))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
        })

        contentHost = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(14), dp(16), dp(14))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        root.addView(contentHost)
        setContentView(root)
    }

    private fun renderHeader() {
        headerHost.removeAllViews()

        if (currentScreen != Screen.HOME) {
            headerHost.addView(topPillButton("← Назад", false) { renderScreen(Screen.HOME) }.apply {
                (layoutParams as LinearLayout.LayoutParams).marginEnd = dp(10)
            })
            val title = if (currentScreen == Screen.BYPASS) "Обход РФ" else "Журнал"
            headerHost.addView(TextView(this).apply {
                text = title
                textSize = 17f
                setTypeface(null, Typeface.BOLD)
                setTextColor(c(R.color.text_primary))
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            })
            return
        }

        val logo = ImageView(this).apply {
            setImageResource(R.mipmap.ic_launcher)
            contentDescription = "AIDA67"
            layoutParams = LinearLayout.LayoutParams(dp(28), dp(28)).apply { marginEnd = dp(8) }
        }
        val wordmark = TextView(this).apply {
            text = "AIDA67"
            textSize = 17.5f
            setTypeface(null, Typeface.BOLD)
            setTextColor(c(R.color.text_primary))
        }
        statusBadge = TextView(this).apply {
            text = if (AidaVpnService.isRunning) "В СЕТИ" else "ОЖИДАНИЕ"
            textSize = 10f
            typeface = Typeface.MONOSPACE
            setTextColor(if (AidaVpnService.isRunning) Color.parseColor("#09090B") else c(R.color.text_muted))
            background = ContextCompat.getDrawable(
                this@MainActivity,
                if (AidaVpnService.isRunning) R.drawable.bg_pill_ok else R.drawable.bg_card
            )
            setPadding(dp(8), dp(3), dp(8), dp(3))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { marginStart = dp(8) }
        }

        val spacerView = View(this).apply {
            layoutParams = LinearLayout.LayoutParams(0, 1, 1f)
        }

        headerHost.addView(logo)
        headerHost.addView(wordmark)
        headerHost.addView(statusBadge)
        headerHost.addView(spacerView)
        headerHost.addView(topPillButton("Обход РФ", false) { renderScreen(Screen.BYPASS) }.apply {
            (layoutParams as LinearLayout.LayoutParams).marginEnd = dp(6)
        })
        headerHost.addView(topPillButton("Логи", false) { renderScreen(Screen.LOGS) })
    }

    private fun topPillButton(label: String, active: Boolean, onClick: () -> Unit): TextView =
        TextView(this).apply {
            text = label
            textSize = 12f
            setTypeface(null, Typeface.BOLD)
            gravity = Gravity.CENTER
            minHeight = dp(36)
            setTextColor(if (active) Color.parseColor("#09090B") else c(R.color.text_primary))
            background = ContextCompat.getDrawable(
                this@MainActivity,
                if (active) R.drawable.bg_pill_ok else R.drawable.bg_card
            )
            setPadding(dp(10), dp(6), dp(10), dp(6))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
            setOnClickListener { onClick() }
        }

    private fun renderScreen(screen: Screen) {
        currentScreen = screen
        renderHeader()
        contentHost.removeAllViews()
        when (screen) {
            Screen.HOME -> renderHome()
            Screen.BYPASS -> renderBypass()
            Screen.LOGS -> renderLogs()
        }
    }

    private fun renderHome() {
        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // 1. Hero connection card (Power dial + Active location with colored circular flag + RU bypass + Share)
        val heroCard = card().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(16), dp(18), dp(16), dp(16))
        }

        powerDial = PowerDialView(this).apply {
            connected = AidaVpnService.isRunning
            busy = AidaVpnService.isConnecting
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            )
            setOnClickListener { toggleVpn() }
        }
        heroCard.addView(powerDial)

        val activeObj = activeProfileObject()
        if (activeObj != null) {
            val activeRow = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(14), 0, dp(10))
            }
            val flag = CountryFlagView(this).apply {
                countryCode = activeObj.optString("country_code")
                layoutParams = LinearLayout.LayoutParams(dp(30), dp(30)).apply { marginEnd = dp(10) }
            }
            val metaCol = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
            metaCol.addView(TextView(this).apply {
                text = activeObj.optString("name")
                textSize = 16f
                setTypeface(null, Typeface.BOLD)
                setTextColor(c(R.color.text_primary))
            })
            val nodes = (activeObj.optJSONArray("balancer_nodes")?.length() ?: 0) + 1
            val ping = if (activeObj.has("last_ping_ms") && !activeObj.isNull("last_ping_ms")) {
                "${activeObj.optInt("last_ping_ms")} ms"
            } else "—"
            metaCol.addView(TextView(this).apply {
                text = if (nodes > 1) "$nodes узл. · $ping" else "${activeObj.optString("protocol").uppercase()} · $ping"
                textSize = 12f
                typeface = Typeface.MONOSPACE
                setTextColor(c(R.color.text_muted))
            })
            activeRow.addView(flag)
            activeRow.addView(metaCol)
            heroCard.addView(activeRow)
        } else {
            heroCard.addView(TextView(this).apply {
                text = "Подписка не добавлена"
                textSize = 15.5f
                setTypeface(null, Typeface.BOLD)
                setTextColor(c(R.color.text_primary))
                setPadding(0, dp(12), 0, dp(8))
            })
        }

        // Inline compact telemetry strip
        val statsRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(12) }
        }
        speedLabel = monoStatValue("0 Б/с")
        trafficLabel = monoStatValue("0 Б")
        uptimeLabel = monoStatValue("00:00:00")
        statsRow.addView(compactStat("Скорость", speedLabel!!))
        statsRow.addView(compactStat("Трафик", trafficLabel!!))
        statsRow.addView(compactStat("Аптайм", uptimeLabel!!))
        heroCard.addView(statsRow)

        // Inline Smart RU bypass row + 1-click Share button
        val smartRuOn = appState.optJSONObject("bypass_config")?.optBoolean("smart_ru_enabled", true) ?: true
        val ruRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
            setPadding(dp(12), dp(6), dp(10), dp(6))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(10) }
        }
        ruRow.addView(TextView(this).apply {
            text = "Обход РФ (Госуслуги и банки напрямую)"
            textSize = 12.5f
            setTextColor(c(R.color.text_primary))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        ruRow.addView(MaterialSwitch(this).apply {
            isChecked = smartRuOn
            setOnCheckedChangeListener { _, checked ->
                val res = JSONObject(NativeBridge.nativeSetSmartRuBypass(checked))
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                }
            }
        })
        heroCard.addView(ruRow)

        val shareBtn = MaterialButton(this).apply {
            text = getString(R.string.share_label)
            isAllCaps = false
            minHeight = dp(46)
            setBackgroundColor(c(R.color.text_primary))
            setTextColor(c(R.color.bg_root))
            cornerRadius = dp(10)
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(46))
            setOnClickListener { shareSubscription("") }
        }
        heroCard.addView(shareBtn)
        col.addView(heroCard)

        col.addView(spacer(14))

        // 2. Subscriptions & Locations header directly on the SAME screen
        val subs = appState.optJSONArray("subscriptions") ?: JSONArray()
        val profiles = appState.optJSONArray("profiles") ?: JSONArray()

        val subHeader = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(2), 0, dp(2), dp(8))
        }
        val titleCol = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        titleCol.addView(TextView(this).apply {
            text = if (subs.length() > 0) "Подписки и локации" else "Локации VPN"
            textSize = 16f
            setTypeface(null, Typeface.BOLD)
            setTextColor(c(R.color.text_primary))
        })
        titleCol.addView(TextView(this).apply {
            text = if (subs.length() > 1) "${subs.length()} подписок · ${profiles.length()} локаций" else "${profiles.length()} локаций"
            textSize = 11.5f
            typeface = Typeface.MONOSPACE
            setTextColor(c(R.color.text_muted))
        })
        subHeader.addView(titleCol)

        subHeader.addView(smallActionBtn(if (showImportDrawer) "×" else "+") {
            showImportDrawer = !showImportDrawer
            renderScreen(Screen.HOME)
        })
        if (profiles.length() > 0) {
            val label = when {
                isPinging -> "Пинг…"
                pingCooldownLeftSec > 0 -> "Пинг (${pingCooldownLeftSec}с)"
                else -> "Пинг"
            }
            val pBtn = smallActionBtn(label) {
                triggerPingWithCooldown()
            }.apply {
                isEnabled = !isPinging && pingCooldownLeftSec == 0
                alpha = if (isEnabled) 1f else 0.55f
            }
            pingBtnRef = pBtn
            subHeader.addView(pBtn)
        }
        col.addView(subHeader)

        // Collapsible inline import drawer
        if (showImportDrawer) {
            val addCard = card()
            val input = EditText(this).apply {
                hint = "https://…, happ://add/…, aida67://… или vless://…"
                setHintTextColor(Color.parseColor("#63636E"))
                setTextColor(c(R.color.text_primary))
                background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
                setPadding(dp(12), dp(10), dp(12), dp(10))
                textSize = 13.5f
                setSingleLine(true)
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT
                ).apply { bottomMargin = dp(8) }
            }
            addCard.addView(input)

            val btnRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            btnRow.addView(MaterialButton(this).apply {
                text = "Вставить"
                isAllCaps = false
                minHeight = dp(44)
                setBackgroundColor(c(R.color.bg_elevated))
                setTextColor(c(R.color.text_primary))
                cornerRadius = dp(9)
                layoutParams = LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginEnd = dp(6) }
                setOnClickListener {
                    val clip = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                    val text = clip.primaryClip?.getItemAt(0)?.coerceToText(this@MainActivity)?.toString()
                    if (!text.isNullOrBlank()) input.setText(text)
                }
            })
            btnRow.addView(MaterialButton(this).apply {
                text = "Добавить"
                isAllCaps = false
                minHeight = dp(44)
                setBackgroundColor(c(R.color.text_primary))
                setTextColor(c(R.color.bg_root))
                cornerRadius = dp(9)
                layoutParams = LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginStart = dp(6) }
                setOnClickListener {
                    val raw = input.text.toString().trim()
                    if (raw.isNotEmpty()) {
                        input.setText("")
                        importRaw(raw)
                    }
                }
            })
            addCard.addView(btnRow)
            col.addView(addCard)
            col.addView(spacer(10))
        }

        // Search box + dynamic locations container
        if (profiles.length() > 0) {
            col.addView(EditText(this).apply {
                hint = "Поиск страны или локации…"
                setHintTextColor(Color.parseColor("#63636E"))
                setTextColor(c(R.color.text_primary))
                background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
                setPadding(dp(14), dp(10), dp(14), dp(10))
                textSize = 13.5f
                setSingleLine(true)
                setText(serverSearchQuery)
                addTextChangedListener(object : TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                        serverSearchQuery = s?.toString().orEmpty()
                        populateLocationsList()
                    }
                    override fun afterTextChanged(s: Editable?) {}
                })
            })
            col.addView(spacer(8))
        }

        locationsContainer = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        col.addView(locationsContainer)
        populateLocationsList()

        scroll.addView(col)
        contentHost.addView(scroll)
    }

    private fun populateLocationsList() {
        val host = locationsContainer ?: return
        host.removeAllViews()

        val subs = appState.optJSONArray("subscriptions") ?: JSONArray()
        val profiles = appState.optJSONArray("profiles") ?: JSONArray()
        if (profiles.length() == 0 && subs.length() == 0) {
            val emptyCard = card().apply {
                gravity = Gravity.CENTER_HORIZONTAL
                setPadding(dp(18), dp(22), dp(18), dp(22))
            }
            emptyCard.addView(TextView(this).apply {
                text = "Вставьте ссылку подписки выше"
                textSize = 14.5f
                setTypeface(null, Typeface.BOLD)
                setTextColor(c(R.color.text_primary))
            })
            emptyCard.addView(TextView(this).apply {
                text = "Поддерживаются Happ, Sing-box, Xray, Clash и ключи VLESS / Trojan / SS / Hy2."
                textSize = 12.5f
                gravity = Gravity.CENTER
                setTextColor(c(R.color.text_muted))
                setPadding(0, dp(4), 0, 0)
            })
            host.addView(emptyCard)
            return
        }

        val activeId = appState.optString("active_profile_id")
        val sq = serverSearchQuery.trim().lowercase()

        val allProfiles = mutableListOf<JSONObject>()
        for (i in 0 until profiles.length()) {
            profiles.optJSONObject(i)?.let { allProfiles.add(it) }
        }

        val knownSubIds = mutableSetOf<String>()
        for (sIdx in 0 until subs.length()) {
            val sub = subs.optJSONObject(sIdx) ?: continue
            val subId = sub.optString("id")
            val subTitle = sub.optString("title").ifBlank { "Подписка" }
            knownSubIds.add(subId)

            val subProfiles = allProfiles.filter { p ->
                p.optString("subscription_id") == subId &&
                    (sq.isEmpty() || p.optString("name").lowercase().contains(sq) || p.optString("country_code").lowercase().contains(sq))
            }
            if (sq.isNotEmpty() && subProfiles.isEmpty()) continue

            val isCollapsed = collapsedSubIds.contains(subId) && sq.isEmpty()
            val groupHeader = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(2), dp(6), dp(2), dp(6))
            }
            val toggleArea = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
                setOnClickListener {
                    if (collapsedSubIds.contains(subId)) collapsedSubIds.remove(subId) else collapsedSubIds.add(subId)
                    populateLocationsList()
                }
            }
            toggleArea.addView(TextView(this).apply {
                text = if (isCollapsed) "▸  " else "▾  "
                textSize = 13f
                setTextColor(c(R.color.text_muted))
            })
            toggleArea.addView(TextView(this).apply {
                text = subTitle
                textSize = 13.5f
                setTypeface(null, Typeface.BOLD)
                setTextColor(c(R.color.text_primary))
            })
            toggleArea.addView(TextView(this).apply {
                text = "  ${subProfiles.size}"
                textSize = 11.5f
                typeface = Typeface.MONOSPACE
                setTextColor(c(R.color.text_muted))
            })
            groupHeader.addView(toggleArea)

            groupHeader.addView(smallActionBtn("↻") {
                lifecycleScope.launch {
                    val res = withContext(Dispatchers.IO) { JSONObject(NativeBridge.nativeRefreshSubscription(subId)) }
                    if (res.optBoolean("ok", false)) {
                        appState = res.optJSONObject("data") ?: appState
                        toast("Подписка обновлена")
                        renderScreen(Screen.HOME)
                    } else {
                        toast(res.optString("error"))
                    }
                }
            })
            groupHeader.addView(smallActionBtn("🗑") {
                android.app.AlertDialog.Builder(this)
                    .setTitle("Удалить подписку?")
                    .setMessage("Подписка «$subTitle» и все её локации будут удалены.")
                    .setPositiveButton("Удалить") { _, _ ->
                        val res = JSONObject(NativeBridge.nativeDeleteSubscription(subId))
                        if (res.optBoolean("ok", false)) {
                            appState = res.optJSONObject("data") ?: appState
                            collapsedSubIds.remove(subId)
                            toast("Подписка удалена")
                            renderScreen(Screen.HOME)
                        } else {
                            toast(res.optString("error"))
                        }
                    }
                    .setNegativeButton("Отмена", null)
                    .show()
            })
            host.addView(groupHeader)

            if (!isCollapsed) {
                for (p in subProfiles) {
                    renderProfileCard(host, p, activeId)
                }
            }
        }

        val standalone = allProfiles.filter { p ->
            val sid = p.optString("subscription_id")
            (sid.isBlank() || sid == "null" || !knownSubIds.contains(sid)) &&
                (sq.isEmpty() || p.optString("name").lowercase().contains(sq) || p.optString("country_code").lowercase().contains(sq))
        }
        if (standalone.isNotEmpty()) {
            if (subs.length() > 0) {
                host.addView(TextView(this).apply {
                    text = "Отдельные ключи · ${standalone.size}"
                    textSize = 12.5f
                    setTypeface(null, Typeface.BOLD)
                    setTextColor(c(R.color.text_muted))
                    setPadding(dp(2), dp(8), dp(2), dp(6))
                })
            }
            for (p in standalone) {
                renderProfileCard(host, p, activeId)
            }
        }
    }

    private fun renderProfileCard(host: LinearLayout, p: JSONObject, activeId: String) {
            val name = p.optString("name")
            val code = p.optString("country_code")
            val subtitle = p.optString("subtitle").takeIf { it.isNotBlank() && it != "null" }
            val pid = p.optString("id")
            val isActive = pid == activeId
            val nodesCount = (p.optJSONArray("balancer_nodes")?.length() ?: 0) + 1

            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = ContextCompat.getDrawable(
                    this@MainActivity,
                    if (isActive) R.drawable.bg_card_elevated else R.drawable.bg_card
                )
                setPadding(dp(14), dp(12), dp(14), dp(12))
                layoutParams = LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT
                ).apply { bottomMargin = dp(7) }
            }

            row.addView(CountryFlagView(this).apply {
                countryCode = code
                layoutParams = LinearLayout.LayoutParams(dp(34), dp(34)).apply { marginEnd = dp(12) }
            })

            val infoCol = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            infoCol.addView(TextView(this).apply {
                text = name
                textSize = 14.5f
                setTypeface(null, Typeface.BOLD)
                setTextColor(c(R.color.text_primary))
            })
            val subText = subtitle
                ?: if (nodesCount > 1) "$nodesCount узлов · ${p.optString("protocol").uppercase()} ${p.optString("security").uppercase()}"
                else "${p.optString("protocol").uppercase()} ${p.optString("security").uppercase()}"
            infoCol.addView(TextView(this).apply {
                text = subText
                textSize = 11.5f
                setTextColor(c(R.color.text_muted))
            })
            row.addView(infoCol)

            if (isPinging) {
                val spinWrap = LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                }
                spinWrap.addView(TextView(this).apply {
                    text = "пинг…"
                    textSize = 11.5f
                    typeface = Typeface.MONOSPACE
                    setTextColor(c(R.color.text_muted))
                    setPadding(0, 0, dp(6), 0)
                })
                spinWrap.addView(ProgressBar(this).apply {
                    isIndeterminate = true
                    indeterminateTintList = android.content.res.ColorStateList.valueOf(c(R.color.text_primary))
                    layoutParams = LinearLayout.LayoutParams(dp(16), dp(16))
                })
                row.addView(spinWrap)
            } else {
                val ping = if (p.has("last_ping_ms") && !p.isNull("last_ping_ms")) "${p.optInt("last_ping_ms")} ms" else "—"
                row.addView(TextView(this).apply {
                    text = if (isActive) "$ping  ●" else ping
                    textSize = 12f
                    typeface = Typeface.MONOSPACE
                    setTextColor(c(if (isActive) R.color.text_primary else R.color.text_muted))
                })
            }

            row.setOnClickListener {
                val res = JSONObject(NativeBridge.nativeSelectProfile(pid))
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                    toast("Выбрано: $name")
                    renderScreen(Screen.HOME)
                    if (AidaVpnService.isRunning) {
                        startVpnService()
                    }
                }
            }
            host.addView(row)
    }

    private fun renderBypass() {
        val bypass = appState.optJSONObject("bypass_config") ?: JSONObject()
        val masterCard = card()
        val masterRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        masterRow.addView(TextView(this).apply {
            text = "Автообход Госуслуг и банков РФ"
            textSize = 15f
            setTypeface(null, Typeface.BOLD)
            setTextColor(c(R.color.text_primary))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        masterRow.addView(MaterialSwitch(this).apply {
            isChecked = bypass.optBoolean("smart_ru_enabled", true)
            setOnCheckedChangeListener { _, isChecked ->
                val res = JSONObject(NativeBridge.nativeSetSmartRuBypass(isChecked))
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                }
            }
        })
        masterCard.addView(masterRow)

        val enabledCats = mutableSetOf<String>()
        val catArr = bypass.optJSONArray("enabled_categories") ?: JSONArray()
        for (i in 0 until catArr.length()) enabledCats.add(catArr.optString(i))

        val chipScroll = HorizontalScrollView(this).apply { isHorizontalScrollBarEnabled = false }
        val chipGroup = ChipGroup(this).apply { isSingleSelection = false }
        RuPresets.categories.forEach { cat ->
            chipGroup.addView(Chip(this).apply {
                text = cat.title
                isCheckable = true
                isChecked = enabledCats.contains(cat.id)
                setOnCheckedChangeListener { _, checked ->
                    val res = JSONObject(NativeBridge.nativeSetBypassCategory(cat.id, checked))
                    if (res.optBoolean("ok", false)) {
                        appState = res.optJSONObject("data") ?: appState
                        syncExcludedFlagsFromState()
                        filterAndShowApps()
                    }
                }
            })
        }
        chipScroll.addView(chipGroup)
        masterCard.addView(chipScroll)
        contentHost.addView(masterCard)

        contentHost.addView(spacer(10))

        contentHost.addView(EditText(this).apply {
            hint = "Поиск приложения (Сбер, Госуслуги…)…"
            setHintTextColor(Color.parseColor("#63636E"))
            setTextColor(c(R.color.text_primary))
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
            setPadding(dp(14), dp(11), dp(14), dp(11))
            textSize = 14f
            setSingleLine(true)
            setText(appSearchQuery)
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    appSearchQuery = s?.toString().orEmpty()
                    filterAndShowApps()
                }
                override fun afterTextChanged(s: Editable?) {}
            })
        })

        val filterGroup = ChipGroup(this).apply { isSingleSelection = true }
        listOf("all" to "Все", "excluded" to "Без VPN", "ru" to "РФ-сервисы").forEach { (id, title) ->
            filterGroup.addView(Chip(this).apply {
                text = title
                isCheckable = true
                isChecked = appsFilter == id
                setOnClickListener {
                    appsFilter = id
                    filterAndShowApps()
                }
            })
        }
        contentHost.addView(filterGroup)

        val recycler = RecyclerView(this).apply {
            layoutManager = LinearLayoutManager(this@MainActivity)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        appsAdapter = AppsAdapter(emptyList()) { _, _ -> persistExcludedApps() }
        recycler.adapter = appsAdapter
        contentHost.addView(recycler)
        filterAndShowApps()
    }

    private fun renderLogs() {
        val logCard = card().apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }
        val topRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(8))
        }
        topRow.addView(TextView(this).apply {
            text = "Журнал движка Rust"
            textSize = 15.5f
            setTextColor(c(R.color.text_primary))
            setTypeface(null, Typeface.BOLD)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        topRow.addView(smallActionBtn("Копировать") {
            copyToClipboard(logsTextView?.text?.toString().orEmpty(), "Логи скопированы")
        })
        logCard.addView(topRow)

        val scroll = ScrollView(this).apply {
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        logsTextView = TextView(this).apply {
            text = "Ожидание подключения…"
            textSize = 11.5f
            typeface = Typeface.MONOSPACE
            setTextColor(c(R.color.text_muted))
        }
        scroll.addView(logsTextView)
        logCard.addView(scroll)
        contentHost.addView(logCard)
    }

    private fun compactStat(label: String, valueView: TextView): LinearLayout =
        LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            addView(TextView(this@MainActivity).apply {
                text = label
                textSize = 11f
                setTextColor(c(R.color.text_muted))
            })
            addView(valueView)
        }

    private fun monoStatValue(text: String): TextView = TextView(this).apply {
        this.text = text
        textSize = 13.5f
        typeface = Typeface.MONOSPACE
        setTextColor(c(R.color.text_primary))
    }

    private fun triggerPingWithCooldown() {
        if (isPinging || pingCooldownLeftSec > 0) return
        isPinging = true
        pingBtnRef?.apply {
            text = "Пинг…"
            isEnabled = false
            alpha = 0.55f
        }
        populateLocationsList()

        lifecycleScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching { JSONObject(NativeBridge.nativePingAll()) }.getOrNull()
            }
            isPinging = false
            if (res != null && res.optBoolean("ok", false)) {
                val d = res.optJSONObject("data")
                appState = d?.optJSONObject("state") ?: appState
                toast("Доступно локаций: ${d?.optInt("reachable", 0)}")
            } else {
                val err = res?.optString("error").orEmpty()
                toast(if (err.isNotBlank()) "Ошибка пинга: $err" else "Не удалось выполнить пинг")
            }
            // Enforce 5-second cooldown before Ping can be clicked again.
            pingCooldownLeftSec = 5
            if (currentScreen == Screen.HOME) renderScreen(Screen.HOME)
            while (pingCooldownLeftSec > 0) {
                delay(1000)
                pingCooldownLeftSec -= 1
                pingBtnRef?.apply {
                    text = if (pingCooldownLeftSec > 0) "Пинг (${pingCooldownLeftSec}с)" else "Пинг"
                    isEnabled = !isPinging && pingCooldownLeftSec == 0
                    alpha = if (isEnabled) 1f else 0.55f
                }
            }
        }
    }

    private fun toggleVpn() {
        if (AidaVpnService.isConnecting) {
            val stop = Intent(this, AidaVpnService::class.java).apply { action = AidaVpnService.ACTION_STOP }
            startService(stop)
            powerDial?.busy = false
            toast("Отмена подключения…")
            return
        }
        if (AidaVpnService.isRunning) {
            val stop = Intent(this, AidaVpnService::class.java).apply { action = AidaVpnService.ACTION_STOP }
            startService(stop)
            powerDial?.connected = false
            powerDial?.busy = false
            toast("Отключено")
        } else {
            if (activeProfileObject() == null) {
                showImportDrawer = true
                renderScreen(Screen.HOME)
                toast("Сначала добавьте подписку или ключ")
                return
            }
            val prepared = VpnService.prepare(this)
            if (prepared != null) {
                vpnPermissionLauncher.launch(prepared)
            } else {
                startVpnService()
            }
        }
    }

    private fun startVpnService() {
        powerDial?.busy = true
        statusBadge?.text = "ПОДКЛЮЧЕНИЕ…"
        val activeObj = activeProfileObject()
        val activeId = activeObj?.optString("id").orEmpty()
        val start = Intent(this, AidaVpnService::class.java).apply {
            action = AidaVpnService.ACTION_START
            putExtra(AidaVpnService.EXTRA_PROFILE_ID, activeId)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(start)
        } else {
            startService(start)
        }
    }

    private fun importRaw(raw: String) {
        lifecycleScope.launch {
            val res = withContext(Dispatchers.IO) { JSONObject(NativeBridge.nativeImport(raw)) }
            if (res.optBoolean("ok", false)) {
                val data = res.optJSONObject("data")
                appState = data?.optJSONObject("state") ?: appState
                showImportDrawer = false
                toast(data?.optString("message") ?: "Добавлено")
                renderScreen(Screen.HOME)
            } else {
                toast(res.optString("error", "Ошибка импорта"))
            }
        }
    }

    private fun shareSubscription(targetId: String) {
        val res = JSONObject(NativeBridge.nativeGenerateShareLink(targetId))
        if (!res.optBoolean("ok", false)) {
            toast(res.optString("error", "Добавьте подписку, чтобы поделиться"))
            return
        }
        val url = res.optString("data")
        copyToClipboard(url, "Ссылка скопирована")
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, url)
        }
        startActivity(Intent.createChooser(send, "Поделиться подпиской AIDA67"))
    }

    private fun loadInstalledAppsAsync() {
        lifecycleScope.launch {
            val excluded = readExcludedSet()
            val list = withContext(Dispatchers.IO) {
                val pm = packageManager
                pm.getInstalledApplications(PackageManager.GET_META_DATA)
                    .filter { it.packageName != packageName && pm.getLaunchIntentForPackage(it.packageName) != null }
                    .map { info ->
                        InstalledAppItem(
                            packageName = info.packageName,
                            label = pm.getApplicationLabel(info).toString(),
                            icon = runCatching { pm.getApplicationIcon(info) }.getOrNull(),
                            categoryBadge = RuPresets.badgeFor(info.packageName),
                            excluded = excluded.contains(info.packageName)
                        )
                    }
                    .sortedWith(
                        compareByDescending<InstalledAppItem> { it.categoryBadge != null }
                            .thenByDescending { it.excluded }
                            .thenBy { it.label.lowercase() }
                    )
            }
            installedApps = list
            if (currentScreen == Screen.BYPASS) filterAndShowApps()
        }
    }

    private fun syncExcludedFlagsFromState() {
        val excluded = readExcludedSet()
        installedApps.forEach { it.excluded = excluded.contains(it.packageName) }
    }

    private fun readExcludedSet(): Set<String> {
        val out = mutableSetOf<String>()
        val arr = appState.optJSONObject("bypass_config")?.optJSONArray("excluded_apps") ?: return out
        for (i in 0 until arr.length()) out.add(arr.optString(i))
        return out
    }

    private fun persistExcludedApps() {
        val arr = JSONArray()
        installedApps.filter { it.excluded }.forEach { arr.put(it.packageName) }
        val res = JSONObject(NativeBridge.nativeSetExcludedApps(arr.toString()))
        if (res.optBoolean("ok", false)) {
            appState = res.optJSONObject("data") ?: appState
        }
    }

    private fun filterAndShowApps() {
        val q = appSearchQuery.trim().lowercase()
        val filtered = installedApps.filter { app ->
            val matchFilter = when (appsFilter) {
                "excluded" -> app.excluded
                "ru" -> app.categoryBadge != null
                else -> true
            }
            val matchQuery = q.isEmpty() ||
                app.label.lowercase().contains(q) ||
                app.packageName.lowercase().contains(q)
            matchFilter && matchQuery
        }
        appsAdapter?.submitList(filtered)
    }

    private fun startTelemetryPolling() {
        lifecycleScope.launch {
            while (true) {
                AidaVpnService.consumeLastError()?.let { errMsg ->
                    powerDial?.busy = false
                    powerDial?.connected = false
                    toast("Ошибка VPN: $errMsg")
                }

                val res = runCatching { JSONObject(NativeBridge.nativeGetTelemetry()) }.getOrNull()
                val data = res?.optJSONObject("data")
                val t = data?.optJSONObject("telemetry")
                val connecting = AidaVpnService.isConnecting
                val running = AidaVpnService.isRunning && (t?.optBoolean("running", true) ?: true)

                statusBadge?.text = when {
                    connecting -> "ПОДКЛЮЧЕНИЕ…"
                    running -> "В СЕТИ"
                    else -> "ОЖИДАНИЕ"
                }
                statusBadge?.setTextColor(if (running) Color.parseColor("#09090B") else c(R.color.text_muted))
                statusBadge?.background = ContextCompat.getDrawable(
                    this@MainActivity,
                    if (running) R.drawable.bg_pill_ok else R.drawable.bg_card
                )
                powerDial?.busy = connecting
                powerDial?.connected = running

                if (t != null) {
                    speedLabel?.text = "${formatBytes(t.optLong("rx_bps"))}/с"
                    trafficLabel?.text = formatBytes(t.optLong("rx_bytes") + t.optLong("tx_bytes"))
                    uptimeLabel?.text = formatUptime(t.optLong("uptime_secs"))
                }

                if (currentScreen == Screen.LOGS) {
                    val logs = data?.optJSONArray("logs") ?: JSONArray()
                    val sb = StringBuilder()
                    for (i in 0 until logs.length()) {
                        val row = logs.optJSONObject(i) ?: continue
                        sb.append('[').append(row.optString("timestamp")).append("] ")
                            .append(row.optString("message")).append('\n')
                    }
                    logsTextView?.text = if (sb.isEmpty()) "Ожидание подключения…" else sb.toString()
                }
                delay(500)
            }
        }
    }

    private fun activeProfileObject(): JSONObject? {
        val activeId = appState.optString("active_profile_id")
        val profiles = appState.optJSONArray("profiles") ?: return null
        for (i in 0 until profiles.length()) {
            val p = profiles.optJSONObject(i) ?: continue
            if (p.optString("id") == activeId) return p
        }
        return if (profiles.length() > 0) profiles.optJSONObject(0) else null
    }

    private fun card(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_card)
        setPadding(dp(16), dp(14), dp(16), dp(14))
    }

    private fun smallActionBtn(label: String, onClick: () -> Unit): MaterialButton =
        MaterialButton(this).apply {
            text = label
            textSize = 12f
            isAllCaps = false
            minWidth = dp(40)
            minHeight = dp(38)
            setPadding(dp(10), 0, dp(10), 0)
            cornerRadius = dp(9)
            setBackgroundColor(c(R.color.bg_elevated))
            setTextColor(c(R.color.text_primary))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                dp(38)
            ).apply { marginStart = dp(6) }
            setOnClickListener { onClick() }
        }

    private fun spacer(heightDp: Int): View = View(this).apply {
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(heightDp))
    }

    private fun copyToClipboard(text: String, okMessage: String) {
        val clip = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clip.setPrimaryClip(ClipData.newPlainText("AIDA67", text))
        toast(okMessage)
    }

    private fun formatBytes(bytes: Long): String {
        val kb = 1024.0
        val mb = kb * 1024.0
        return when {
            bytes >= mb -> String.format("%.1f МБ", bytes / mb)
            bytes >= kb -> String.format("%.0f КБ", bytes / kb)
            else -> "$bytes Б"
        }
    }

    private fun formatUptime(secs: Long): String {
        val h = secs / 3600
        val m = (secs % 3600) / 60
        val s = secs % 60
        return String.format("%02d:%02d:%02d", h, m, s)
    }

    private fun toast(msg: String) {
        Toast.makeText(this, msg, Toast.LENGTH_LONG).show()
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()
    private fun c(colorRes: Int): Int = ContextCompat.getColor(this, colorRes)
}
