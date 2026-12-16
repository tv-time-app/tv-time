//! Local UI copy, separate from metadata language and user-provided titles.
use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Arabic,
    French,
    Spanish,
    #[default]
    #[serde(other)]
    English,
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::English => "English",
            Self::Arabic => "العربية",
            Self::French => "Français",
            Self::Spanish => "Español",
        })
    }
}

// English literals are keys. Only explicit UI strings enter this lookup.
#[rustfmt::skip]
const STRINGS: &[[&str;4]] = &[
    ["Calendar","التقويم","Calendrier","Calendario"],
    ["Library","المكتبة","Bibliothèque","Biblioteca"],
    ["Discover","اكتشف","Découvrir","Descubrir"],
    ["Downloads","التنزيلات","Transferts","Descargas"],
    ["All shows","كل المسلسلات","Toutes les séries","Todas las series"],
    ["Unwatched this month","لم أشاهدها هذا الشهر","À voir ce mois-ci","Pendientes de este mes"],
    ["Sort by","ترتيب حسب","Trier par","Ordenar por"],
    ["Unwatched","لم أشاهدها","À voir","Pendientes"],
    ["Sync","المزامنة","Synchro","Sincronizar"],
    ["Open downloads","فتح التنزيلات","Ouvrir les transferts","Abrir descargas"],
    ["Settings","الإعدادات","Réglages","Ajustes"],
    ["Cannot open your library","تعذّر فتح مكتبتك","Impossible d’ouvrir la bibliothèque","No se puede abrir tu biblioteca"],
    ["Dismiss","إخفاء","Fermer","Cerrar"],
    ["Playback & subtitles","التشغيل والترجمة","Lecture et sous-titres","Reproducción y subtítulos"],
    ["Link a transfer","ربط تنزيل","Associer un transfert","Vincular una descarga"],
    ["Time unknown","الوقت غير معروف","Heure inconnue","Hora desconocida"],
    ["✓ Downloaded","✓ تم التنزيل","✓ Téléchargé","✓ Descargado"],
    ["Downloaded","تم التنزيل","Téléchargé","Descargado"],
    ["✓ Watched","✓ تمت المشاهدة","✓ Vu","✓ Visto"],
    ["Watched","تمت المشاهدة","Vu","Visto"],
    ["Jump to month","اختر الشهر","Choisir un mois","Elegir mes"],
    ["Close","إغلاق","Fermer","Cerrar"],
    ["Return to today","العودة إلى اليوم","Revenir à aujourd’hui","Volver a hoy"],
    ["Remove this show and its history?","إزالة المسلسل وسجل مشاهدته؟","Retirer la série et son historique ?","¿Eliminar la serie y su historial?"],
    ["Cancel","إلغاء","Annuler","Cancelar"],
    ["Remove","إزالة","Retirer","Eliminar"],
    ["Updating…","جارٍ التحديث…","En cours…","Actualizando…"],
    ["Refresh","تحديث","Actualiser","Actualizar"],
    ["Hide","إخفاء","Masquer","Ocultar"],
    ["Details","التفاصيل","Détails","Detalles"],
    ["Loading details…","جارٍ تحميل التفاصيل…","Chargement des détails…","Cargando detalles…"],
    ["Show on calendar","إظهار في التقويم","Afficher dans le calendrier","Mostrar en el calendario"],
    ["Specials","حلقات خاصة","Hors-série","Especiales"],
    ["Default","افتراضي","Par défaut","Por defecto"],
    ["Show","إظهار","Afficher","Mostrar"],
    ["Auto-download this session","تنزيل تلقائي خلال هذه الجلسة","Télécharger durant cette session","Descargar en esta sesión"],
    ["No episodes listed yet.","لا توجد حلقات مدرجة بعد.","Aucun épisode annoncé.","Aún no hay episodios."],
    ["No matching episodes.","لا توجد حلقات مطابقة.","Aucun épisode correspondant.","No hay episodios coincidentes."],
    ["Show earlier episodes","عرض الحلقات الأقدم","Voir les épisodes précédents","Ver episodios anteriores"],
    ["Mark aired episodes watched","تحديد الحلقات المعروضة كمشاهَدة","Marquer les épisodes diffusés comme vus","Marcar como vistos los episodios emitidos"],
    ["No episodes scheduled.","لا توجد حلقات مجدولة.","Aucun épisode prévu.","No hay episodios programados."],
    ["+  Add a show","+  إضافة مسلسل","+  Ajouter une série","+  Añadir una serie"],
    ["Mark day watched","تحديد حلقات اليوم كمشاهَدة","Tout marquer comme vu","Marcar el día como visto"],
    ["No unwatched episodes this month.","شاهدت كل حلقات هذا الشهر.","Aucun épisode à voir ce mois-ci.","No hay episodios pendientes este mes."],
    ["All seasons","كل المواسم","Toutes les saisons","Temporadas"],
    ["Season","الموسم","Saison","Temporada"],
    ["Mark unwatched","تحديد كغير مشاهَدة","Marquer comme non vu","Marcar como no visto"],
    ["Mark all watched","تحديد الكل كمشاهَد","Tout marquer comme vu","Marcar todo como visto"],
    ["Mark season watched","تحديد الموسم كمشاهَد","Marquer la saison vue","Marcar temporada vista"],
    ["Caught up","شاهدت كل الحلقات","À jour","Al día"],
    ["Mark watched","تحديد كمشاهَدة","Marquer comme vu","Marcar como visto"],
    ["Previous week","الأسبوع السابق","Semaine précédente","Semana anterior"],
    ["Previous month","الشهر السابق","Mois précédent","Mes anterior"],
    ["Next week","الأسبوع التالي","Semaine suivante","Semana siguiente"],
    ["Next month","الشهر التالي","Mois suivant","Mes siguiente"],
    ["Month","شهر","Mois","Mes"],
    ["Week","أسبوع","Semaine","Semana"],
    ["Today","اليوم","Aujourd’hui","Hoy"],
    ["Sync & backups","المزامنة والنسخ الاحتياطي","Synchro et sauvegardes","Sincronización y copias"],
    ["Add show","إضافة مسلسل","Ajouter une série","Añadir serie"],
    ["‹  All settings","‹  كل الإعدادات","‹  Tous les réglages","‹  Todos los ajustes"],
    ["Dark","داكن","Sombre","Oscuro"],
    ["Light","فاتح","Clair","Claro"],
    ["System","النظام","Système","Sistema"],
    ["Appearance","المظهر","Apparence","Apariencia"],
    ["Interface language","لغة الواجهة","Langue de l’interface","Idioma de la interfaz"],
    ["Show artwork","عرض صور المسلسلات","Afficher les illustrations","Mostrar imágenes"],
    ["Calendar options","خيارات التقويم","Options du calendrier","Opciones del calendario"],
    ["Library & metadata","المكتبة والبيانات","Bibliothèque et métadonnées","Biblioteca y metadatos"],
    ["Desktop & alerts","سطح المكتب والتنبيهات","Bureau et alertes","Escritorio y avisos"],
    ["Start weeks on Monday","بدء الأسبوع يوم الاثنين","Commencer le lundi","Empezar la semana en lunes"],
    ["Show specials","عرض الحلقات الخاصة","Afficher les hors-série","Mostrar especiales"],
    ["Show episode numbers","عرض أرقام الحلقات","Numéroter les épisodes","Mostrar números de episodio"],
    ["Group same-day episodes","تجميع حلقات اليوم نفسه","Regrouper par jour","Agrupar episodios del mismo día"],
    ["Highlight downloads","تمييز التنزيلات","Signaler les téléchargements","Destacar descargas"],
    ["Rotate artwork","تبديل الصور تلقائيًا","Alterner les illustrations","Alternar imágenes"],
    ["Artwork intensity","وضوح الصور","Intensité des illustrations","Intensidad de las imágenes"],
    ["Dates and times follow this device. Arrow keys move through the calendar.","يستخدم التقويم توقيت جهازك. استخدم الأسهم للتنقل بين التواريخ.","Les dates et heures suivent cet appareil. Utilisez les flèches pour parcourir le calendrier.","Se usa la hora local del dispositivo. Usa las flechas para recorrer el calendario."],
    ["Link watches and downloads","ربط المشاهدة بالتنزيل","Lier visionnage et téléchargement","Vincular vistos y descargas"],
    ["Watching marks an episode downloaded. Clearing its download also clears its watched status.","تُعدّ الحلقة المشاهَدة منزّلة. إلغاء علامة التنزيل يلغي علامة المشاهدة أيضًا.","Un épisode vu est marqué comme téléchargé. Retirer ce statut le marque aussi comme non vu.","Al ver un episodio se marca como descargado. Quitar la marca de descarga también lo marca como no visto."],
    ["Refresh every 12 hours","التحديث كل ١٢ ساعة","Actualiser toutes les 12 heures","Actualizar cada 12 horas"],
    ["Cancel refresh","إلغاء التحديث","Annuler l’actualisation","Cancelar actualización"],
    ["Refresh library","تحديث المكتبة","Actualiser la bibliothèque","Actualizar biblioteca"],
    ["Show language","لغة المسلسلات","Langue des séries","Idioma de las series"],
    ["Translated descriptions use Trakt when available. Original titles remain searchable.","تأتي الأوصاف المترجمة من Trakt عند توفرها. يبقى البحث بالعناوين الأصلية متاحًا.","Les résumés traduits viennent de Trakt si disponibles. La recherche accepte les titres originaux.","Las descripciones traducidas se obtienen de Trakt cuando están disponibles. Puedes buscar por el título original."],
    ["Find a show","ابحث عن مسلسل","Chercher une série","Buscar una serie"],
    ["Filter shows","تصفية المسلسلات","Filtrer les séries","Filtrar series"],
    ["Posters","ملصقات","Affiches","Pósteres"],
    ["List","قائمة","Liste","Lista"],
    ["Airing today","يُعرض اليوم","Diffusées ce jour","Hoy en emisión"],
    ["Trending","رائج","Tendances","Tendencias"],
    ["Search","بحث","Chercher","Buscar"],
    ["+  Add show","+  إضافة مسلسل","+  Ajouter","+  Añadir"],
    ["Loading from TVmaze…","جارٍ التحميل من TVmaze…","Chargement depuis TVmaze…","Cargando desde TVmaze…"],
    ["No matches. Try another title.","لا توجد نتائج. جرّب عنوانًا آخر.","Aucun résultat. Essayez un autre titre.","Sin resultados. Prueba otro título."],
    ["Trending on Trakt","رائج على Trakt","Tendances sur Trakt","Tendencias en Trakt"],
    ["Airing today in the US","يُعرض اليوم في أمريكا","Aujourd’hui aux États-Unis","Hoy en Estados Unidos"],
    ["In library","في المكتبة","En bibliothèque","En tu biblioteca"],
    ["+  Add to library","+  إضافة للمكتبة","+  Ajouter","+  Añadir"],
    ["+  Add","+  إضافة","+  Ajouter","+  Añadir"],
    ["Enter a title and press Return to search.","أدخل عنوانًا واضغط على مفتاح الإدخال للبحث.","Saisissez un titre et appuyez sur Entrée.","Escribe un título y pulsa Intro para buscar."],
    ["No shows match this filter.","لا توجد مسلسلات مطابقة.","Aucune série ne correspond à ce filtre.","No hay series con este filtro."],
    ["No episodes yet","لا توجد حلقات بعد","Aucun épisode","Sin episodios"],
    ["Clear filter","مسح التصفية","Effacer le filtre","Quitar filtro"],
    ["Retry","إعادة المحاولة","Réessayer","Reintentar"],
    ["Browse","تصفح","Parcourir","Explorar"],
    ["Genre","النوع","Genre","Género"],
    ["All genres","كل الأنواع","Tous les genres","Todos los géneros"],
    ["On TV this week","هذا الأسبوع","Cette semaine","Esta semana"],
    ["Your library","مكتبتك","Votre bibliothèque","Tu biblioteca"],
    ["Add a show or import your history in Settings.","أضف مسلسلًا أو استورد سجل المشاهدة من Trakt أو من نسخة احتياطية.","Ajoutez une série ou importez votre historique depuis Trakt ou une sauvegarde.","Añade una serie o importa tu historial desde Trakt o una copia de seguridad."],
    ["Title","العنوان","Titre","Título"],
    ["Last watched","آخر مشاهدة","Dernier vu","Último visto"],
    ["Progress","التقدم","Progression","Progreso"],
    ["Weekly movie chart","أفلام الأسبوع","Films de la semaine","Películas de la semana"],
    ["Mark aired as downloaded","تحديد الحلقات المعروضة كمنزّلة","Marquer les épisodes diffusés comme téléchargés","Marcar los emitidos como descargados"],
];

#[rustfmt::skip]
const MONTHS:[[&str;12];4]=[
 ["January","February","March","April","May","June","July","August","September","October","November","December"],
 ["يناير","فبراير","مارس","أبريل","مايو","يونيو","يوليو","أغسطس","سبتمبر","أكتوبر","نوفمبر","ديسمبر"],
 ["janvier","février","mars","avril","mai","juin","juillet","août","septembre","octobre","novembre","décembre"],
 ["enero","febrero","marzo","abril","mayo","junio","julio","agosto","septiembre","octubre","noviembre","diciembre"]
];
#[rustfmt::skip]
const SHORT:[[&str;12];4]=[
 ["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"],
 MONTHS[1],
 ["janv.","févr.","mars","avr.","mai","juin","juil.","août","sept.","oct.","nov.","déc."],
 ["ene","feb","mar","abr","may","jun","jul","ago","sept","oct","nov","dic"]
];
#[rustfmt::skip]
const DAYS:[[&str;7];4]=[
 ["Sun","Mon","Tue","Wed","Thu","Fri","Sat"],
 ["الأحد","الاثنين","الثلاثاء","الأربعاء","الخميس","الجمعة","السبت"],
 ["dim.","lun.","mar.","mer.","jeu.","ven.","sam."],
 ["dom","lun","mar","mié","jue","vie","sáb"]
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice<T>(pub T, pub &'static str);
impl<T> fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.1)
    }
}
impl Language {
    pub const ALL: [Self; 4] = [Self::English, Self::Arabic, Self::French, Self::Spanish];
    fn index(self) -> usize {
        match self {
            Self::English => 0,
            Self::Arabic => 1,
            Self::French => 2,
            Self::Spanish => 3,
        }
    }
    pub fn label(self, key: &'static str) -> &'static str {
        if self == Self::English {
            return key;
        }
        STRINGS
            .iter()
            .find(|row| row[0] == key)
            .map(|row| row[self.index()])
            .unwrap_or(key)
    }
    pub fn month(self, d: NaiveDate) -> String {
        format!("{} {}", MONTHS[self.index()][d.month0() as usize], d.year())
    }
    pub fn short(self, d: NaiveDate) -> &'static str {
        SHORT[self.index()][d.month0() as usize]
    }
    pub fn weekday(self, d: NaiveDate) -> &'static str {
        DAYS[self.index()][d.weekday().num_days_from_sunday() as usize]
    }
    pub fn date(self, d: NaiveDate) -> String {
        if self == Self::English {
            d.format("%b %-d, %Y").to_string()
        } else {
            format!("{} {} {}", d.day(), self.short(d), d.year())
        }
    }
    pub fn day(self, d: NaiveDate, long: bool) -> String {
        if self == Self::English {
            d.format(if long { "%A, %b %-d" } else { "%a, %b %-d" })
                .to_string()
        } else {
            format!("{} {} {}", self.weekday(d), d.day(), self.short(d))
        }
    }
    pub fn week(self, d: NaiveDate) -> String {
        let end = d + Days::new(6);
        if self == Self::English {
            format!(
                "{} – {}",
                d.format("%b %-d"),
                end.format(if d.month() == end.month() {
                    "%-d, %Y"
                } else {
                    "%b %-d, %Y"
                })
            )
        } else if end.month() == d.month() {
            format!("{} – {}", d.day(), self.date(end))
        } else {
            format!("{} {} – {}", d.day(), self.short(d), self.date(end))
        }
    }
    pub fn episodes(self, n: usize) -> String {
        let singular = n == 1;
        let unit = match self {
            Self::Arabic if (3..=10).contains(&(n % 100)) || n == 0 => "حلقات",
            Self::Arabic => "حلقة",
            Self::English => {
                if singular {
                    "episode"
                } else {
                    "episodes"
                }
            }
            Self::French => {
                if singular {
                    "épisode"
                } else {
                    "épisodes"
                }
            }
            Self::Spanish => {
                if singular {
                    "episodio"
                } else {
                    "episodios"
                }
            }
        };
        format!("{n} {unit}")
    }
    pub fn more(self, n: usize) -> String {
        match self {
            Self::English => format!("+{n} more"),
            Self::Spanish => format!("+{n} más"),
            Self::French => format!("+{n} autres"),
            Self::Arabic => format!("+{n} أخرى"),
        }
    }
    pub fn shows(self, n: usize) -> String {
        let unit = match self {
            Self::English => {
                if n == 1 {
                    "show"
                } else {
                    "shows"
                }
            }
            Self::Arabic if (3..=10).contains(&(n % 100)) || n == 0 => "مسلسلات",
            Self::Arabic => "مسلسل",
            Self::Spanish => {
                if n == 1 {
                    "serie"
                } else {
                    "series"
                }
            }
            Self::French => {
                if n == 1 {
                    "série"
                } else {
                    "séries"
                }
            }
        };
        format!("{n} {unit}")
    }
    pub fn watched(self, n: usize, total: usize) -> String {
        match self {
            Self::English => format!("{n} of {total} watched"),
            Self::Arabic => format!("شاهدت {n} من {total}"),
            Self::French => format!("{n} vus sur {total}"),
            Self::Spanish => format!("{n} de {total} vistos"),
        }
    }
    pub fn mark(self, n: usize) -> String {
        if self == Self::English {
            if n == 1 {
                "Mark 1 aired episode watched?".into()
            } else {
                format!("Mark {n} aired episodes watched?")
            }
        } else {
            format!("{} ({n})", self.label("Mark aired episodes watched"))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translations_complete_and_unique() {
        let mut keys = std::collections::HashSet::new();
        for row in STRINGS {
            assert!(keys.insert(row[0]));
            assert!(row.iter().all(|v| !v.trim().is_empty()));
        }
        for lang in Language::ALL {
            assert_eq!(lang.label("untranslated"), "untranslated");
        }
    }
    #[test]
    fn translated_dates() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        assert_eq!(Language::English.week(d), "Dec 27 – Jan 2, 2027");
        assert_eq!(Language::Arabic.weekday(d), "الأحد");
        assert_eq!(Language::French.month(d), "décembre 2026");
        assert_eq!(Language::Spanish.week(d), "27 dic – 2 ene 2027");
    }
    #[test]
    fn prefs_keep_legacy_and_unknown_languages() {
        for json in [r#"{"group":false}"#, r#"{"group":false,"language":"xx"}"#] {
            let p: crate::DisplayPrefs = serde_json::from_str(json).unwrap();
            assert_eq!(p.language, Language::English);
            assert!(!p.group);
        }
    }
    #[test]
    fn language_survives_restart_and_never_translates_a_show_title() {
        use crate::{App, Change, Msg, Page, Show, Store};
        use iced_test::Simulator;
        let dir = tempfile::tempdir().unwrap();
        let open = || App::with_store(Store::at(dir.path().into()));
        let mut app = open();
        for lang in Language::ALL {
            let _ = app.update(Msg::Display(Change::Language(lang)));
            drop(app);
            app = open();
            assert_eq!(app.display.language, lang);
            let _ = app.update(Msg::Setting(crate::view::Section::Home));
            let mut sim = Simulator::with_size(Default::default(), app.window, app.view());
            sim.find(lang.label("Interface language")).unwrap();
            drop(sim);
            let _ = app.update(Msg::Go(Page::Library));
            app.library.merge(Show {
                id: 1,
                name: "Today".to_owned(),
                episodes: vec![],
            });
            let mut sim = Simulator::with_size(Default::default(), app.window, app.view());
            sim.click("Today").unwrap();
            assert!(
                sim.into_messages()
                    .any(|message| matches!(message, Msg::Select(1)))
            );
        }
    }
}
