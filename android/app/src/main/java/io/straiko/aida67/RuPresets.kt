package io.straiko.aida67

/**
 * Known Russian apps mirrored from `aida67-core` for instant category badges in the Android UI.
 */
object RuPresets {
    data class CategoryInfo(
        val id: String,
        val title: String,
        val packages: Set<String>
    )

    val categories = listOf(
        CategoryInfo(
            id = "gov",
            title = "Госуслуги",
            packages = setOf(
                "ru.rostel",
                "ru.gosuslugi.pos",
                "ru.gosuslugi.auto",
                "ru.gosuslugi.culture",
                "ru.nalog.lkfl",
                "ru.mos.app",
                "ru.russianpost.client"
            )
        ),
        CategoryInfo(
            id = "banks",
            title = "Банки РФ",
            packages = setOf(
                "ru.sberbankmobile",
                "com.idamob.tinkoff.android",
                "ru.vtb24.mobilebanking.android",
                "ru.alfabank.mobile.android",
                "ru.gazprombank.android.mobilebank.app",
                "ru.raiffeisennews",
                "ru.sovcombank.halva",
                "ru.nspk.mirpay",
                "ru.nspk.sbpay"
            )
        ),
        CategoryInfo(
            id = "marketplaces",
            title = "Маркетплейсы",
            packages = setOf(
                "ru.ozon.app.android",
                "com.wildberries.ru",
                "com.avito.android",
                "ru.yandex.taxi",
                "ru.yandex.yandexmaps",
                "ru.dublgis.dgismobile",
                "ru.kinopoisk",
                "com.vkontakte.android",
                "ru.vk.vkvideo"
            )
        ),
        CategoryInfo(
            id = "telecom",
            title = "Операторы",
            packages = setOf(
                "ru.mts.mymts",
                "ru.megafon.mlk",
                "ru.beeline.services",
                "ru.tele2.mytele2"
            )
        )
    )

    private val packageToCategory: Map<String, String> = buildMap {
        categories.forEach { cat ->
            cat.packages.forEach { pkg -> put(pkg, cat.title) }
        }
    }

    fun badgeFor(packageName: String): String? = packageToCategory[packageName]
}
