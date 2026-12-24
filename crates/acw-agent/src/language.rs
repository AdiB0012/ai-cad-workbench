//! The language the user writes in, as the app tells the model (F-201).
//!
//! A turn that starts with a click has no words of the user: the approval
//! of a plan and the answers to questions reach the model as notes of the
//! app, in English. A build then goes on for many calls whose results are
//! English too, and in two real runs a model came out of it answering an
//! English request in German. So such a note says which language the user
//! writes in: a fact, where the instructions alone left it to be guessed.
//!
//! The app names a language only when it is sure, by the small words that
//! every sentence has and other languages do not. It knows the two the
//! window speaks (NF-19). For any other, and for a request too short to
//! tell, the note repeats how the user's message begins, and the model knows
//! the language by that. A wrong name would do harm, so a doubt names none.

/// A language the app can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    German,
}

impl Language {
    const ALL: [Self; 2] = [Self::English, Self::German];

    /// Its name in English, for the model and for a result.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "German",
        }
    }

    /// Small words that are common in it and in no other language that comes
    /// to mind: they tell it.
    fn small_words(self) -> &'static [&'static str] {
        match self {
            Self::English => &[
                "the", "and", "with", "this", "that", "these", "those", "it", "its", "from",
                "which", "each", "should", "would", "could", "does", "make", "please", "both",
                "into", "they", "their", "them", "there", "where", "when", "what", "how", "you",
                "your", "not", "been", "then", "have",
            ],
            Self::German => &[
                "und", "ist", "ein", "eine", "einen", "einem", "einer", "eines", "nicht", "auf",
                "für", "von", "zu", "zum", "zur", "sich", "soll", "sollen", "ich", "mich", "bitte",
                "mach", "auch", "aus", "bei", "oder", "wie", "sind", "wird", "werden", "noch",
                "nur", "jetzt", "kein", "keine", "beide", "beiden", "diese", "dieser", "dieses",
                "durch", "über", "unter",
            ],
        }
    }

    /// Small words of it that others have too: "are" is Romanian as well,
    /// "has" Spanish, "der" Danish and "das" Portuguese. They tell nothing,
    /// but a text without any of these either is not in it.
    fn shared_words(self) -> &'static [&'static str] {
        match self {
            Self::English => &[
                "is", "are", "was", "has", "be", "can", "will", "in", "of", "to", "on", "for",
                "at", "by", "an", "or", "as", "no", "so", "but", "one", "all",
            ],
            Self::German => &[
                "der", "die", "das", "den", "dem", "des", "es", "er", "hat", "in", "im", "mit",
                "an", "am", "so", "um", "als", "man", "vor", "nach", "alle",
            ],
        }
    }
}

/// How many words of a text count: its start says which language it is in.
const READ: usize = 400;

/// How many letters a message has at least, in bytes, before a note may
/// repeat it: about three words. "ok" and "yes please" have fewer. A word of
/// Chinese has fewer letters than an English one, but about as many bytes.
const ENOUGH: usize = 12;

/// How many a text has, about 30 words, before the lack of small words says
/// anything.
const LONG: usize = 160;

/// How much of the user's message a note repeats at most, in characters.
const QUOTED: usize = 120;

/// The words of `text`, as far as they count: numbers, signs and single
/// letters, such as the x between two sizes, are none.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|word| word.chars().nth(1).is_some())
        .take(READ)
}

/// How many of the words of `text` are in `list`.
fn count(text: &str, list: &[&str]) -> usize {
    words(text)
        .filter(|word| list.contains(&word.to_lowercase().as_str()))
        .count()
}

/// The language `text` is in, when the app is sure: two small words that
/// tell it at least, one word in six, and four times as many as of the other
/// one.
pub fn of(text: &str) -> Option<Language> {
    let all = words(text).count();
    Language::ALL.into_iter().find(|&language| {
        let hits = count(text, language.small_words());
        let others = Language::ALL.into_iter().filter(|&l| l != language);
        hits >= 2
            && 6 * hits >= all
            && others
                .map(|l| count(text, l.small_words()))
                .all(|n| hits >= 4 * n)
    })
}

/// Whether `text` is in another language than `language`: one the app can
/// tell, or a text of about 30 words with hardly a small word of `language`,
/// fewer than one in ten. In doubt it is not: a list of sizes has few in any
/// language.
pub fn is_another(text: &str, language: Language) -> bool {
    match of(text) {
        Some(found) => found != language,
        None => {
            let own = count(text, language.small_words()) + count(text, language.shared_words());
            letters(text) >= LONG && 10 * own < words(text).count()
        }
    }
}

/// The bytes the words of `text` take.
fn letters(text: &str) -> usize {
    words(text).map(str::len).sum()
}

/// What a note of the app that stands for the user says about their
/// language, from the user's own messages, the newest first. A message too
/// short to tell, such as "ok", gives way to an earlier one. `None` when the
/// user wrote no words at all, such as an image alone.
pub(crate) fn told<'a>(messages: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut short = None;
    for text in messages {
        if let Some(language) = of(text) {
            let name = language.name();
            return Some(format!(
                "The user writes in {name}. Write in {name} whatever they will read, unless they \
                 asked for another language."
            ));
        }
        match letters(text) {
            0 => {}
            ENOUGH.. => return Some(repeated(text)),
            _ => short = short.or(Some(text)),
        }
    }
    short.map(repeated)
}

/// The note that repeats how the user's message `text` begins. The words
/// stand as a JSON string on one line, so they cannot pass for the app's.
fn repeated(text: &str) -> String {
    let line: Vec<&str> = text.split_whitespace().take(READ).collect();
    let line = line.join(" ");
    let begins = match line.char_indices().nth(QUOTED) {
        None => line,
        Some((end, _)) => {
            let begins = &line[..end];
            // At a space, unless the text is one that has hardly any, such
            // as a Chinese one.
            let space = begins.rfind(' ').filter(|&at| at > end / 2);
            format!("{} …", &begins[..space.unwrap_or(end)])
        }
    };
    format!(
        "Write whatever the user will read in the language of their own words, unless they asked \
         for another: {}",
        serde_json::Value::from(begins)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told_of(messages: &[&str]) -> String {
        told(messages.iter().copied()).unwrap()
    }

    #[test]
    fn a_request_says_which_language_it_is_in() {
        for text in [
            "Make it 5 mm thicker",
            "Make a plate of 60 x 40 x 5 mm with four M3 holes, 5 mm from the edges.",
            "The hole is too tight. Make that one wider, please.",
        ] {
            assert_eq!(of(text), Some(Language::English), "{text}");
        }
        for text in [
            "Eine Halterung für einen Motor, 28 mm",
            "Mach bitte eine Platte von 60 x 40 x 5 mm mit vier M3-Löchern.",
            "Das Loch ist zu eng. Mach es bitte 0,2 mm weiter.",
        ] {
            assert_eq!(of(text), Some(Language::German), "{text}");
        }
    }

    /// A wrong name would turn the answers into the wrong language, so a
    /// text in one the app does not know has to stay without a name.
    #[test]
    fn another_language_is_never_taken_for_one_the_app_knows() {
        for text in [
            "Rends la plaque plus épaisse de 3 mm et ajoute quatre trous M3 dans les coins.",
            "Haz una placa de 60 x 40 mm con cuatro agujeros. ¿Has visto el motor? No es la mía.",
            "Fai una piastra di 60 x 40 mm con quattro fori M3 a 5 mm dai bordi.",
            "Maak een plaat van 60 x 40 mm met vier gaten. De plaat is voor een motor en het gat \
             in het midden is 13 mm.",
            "Maak die plaat 5 mm dikker en sit vier gate in die hoeke van die plaat.",
            "Lav en plade på 60 x 40 mm med fire huller. Det er den plade, der holder motoren, og \
             den skal have mit hjul under sig.",
            "Lag en plate med fire hull. Det er den som holder motoren, og den skal ikke være \
             tykkere enn det.",
            "Gör en platta med fyra hål. Det är den som håller motorn, och den ska inte vara \
             tjockare än så.",
            "Fură asta: placa are patru găuri și are 5 mm. Acestea are să fie mai mari.",
            "Fura as pontas das asas das laterais e das bordas da placa.",
            "Zrób płytkę z czterema otworami M3. To ma być uchwyt do silnika i nie może być by za \
             gruby.",
            "Kenarlardan 5 mm uzakta dört delikli bir plaka yap ve köşeleri yuvarla.",
            "Сделай пластину 60 x 40 x 5 мм с четырьмя отверстиями M3.",
            "做一块 60 x 40 x 5 mm 的板，四个 M3 孔，并把角倒圆。",
            "ok",
            "60 x 40 x 5 mm, 4x M3",
            "",
        ] {
            assert_eq!(of(text), None, "{text}");
        }
        // Nor is one with both of them.
        assert_eq!(of("Make the plate thicker, und bitte auf 5 mm."), None);
    }

    #[test]
    fn a_note_names_the_language_of_the_newest_message_that_tells() {
        let english = "The user writes in English. Write in English whatever they will read, \
                       unless they asked for another language.";
        let german = english.replace("English", "German");
        let (en, de) = ("Make the plate thicker.", "Mach bitte eine Platte.");
        assert_eq!(told_of(&[en]), english);
        assert_eq!(told_of(&[de]), german);
        assert_eq!(told_of(&[en, de]), english);
        assert_eq!(told_of(&[de, en]), german);
        // "ok" tells nothing, and neither do sizes.
        assert_eq!(told_of(&["ok", "60 x 40 mm", de, en]), german);
    }

    #[test]
    fn a_note_repeats_words_it_cannot_name_the_language_of() {
        let said = "Write whatever the user will read in the language of their own words, unless \
                    they asked for another: ";
        // A longer one in between is not passed over for an older one.
        assert_eq!(
            told_of(&[
                "ok",
                "Rends la plaque\n plus \"épaisse\".",
                "Make the plate."
            ]),
            format!(r#"{said}"Rends la plaque plus \"épaisse\".""#)
        );
        assert_eq!(
            told_of(&["把板加厚三毫米，再加四个孔", "Make the plate thicker."]),
            format!(r#"{said}"把板加厚三毫米，再加四个孔""#)
        );
        // A short one says more than an older one, once it has some words.
        assert_eq!(
            told_of(&["Mach die Platte dicker", "Make the plate thicker."]),
            format!(r#"{said}"Mach die Platte dicker""#)
        );
        // Too short to be sure, but all there is.
        assert_eq!(told_of(&["Round edges"]), format!(r#"{said}"Round edges""#));
        assert_eq!(told([].into_iter()), None);
        assert_eq!(told(["60 x 40 x 5", "?"].into_iter()), None);
    }

    #[test]
    fn a_note_repeats_only_the_start_of_a_long_message() {
        let long = "Rends la plaque plus épaisse. ".repeat(40);
        let note = told_of(&[&long]);
        assert!(note.ends_with(r#" plus épaisse. …""#), "{note}");
        assert!(note.chars().count() < 240, "{note}");
        let unbroken = "把板加厚三毫米".repeat(100);
        assert!(told_of(&[&unbroken]).ends_with(r#"把 …""#));
        // A cut never splits a letter.
        for n in 2..200 {
            let text = "é".repeat(n) + " " + &"ü ".repeat(200);
            assert!(told_of(&[&text]).ends_with('"'));
        }
    }

    #[test]
    fn a_text_in_another_language_is_noticed_and_a_terse_one_is_not() {
        let english = Language::English;
        let german = "Ich habe das Teil gebaut. Die Maße sind gemessen, und es ist 5 mm hoch.";
        assert!(is_another(german, english));
        assert!(!is_another(german, Language::German));
        // One the app cannot name, once it is long enough.
        let french = "J'ai construit la pièce demandée. Les dimensions sont mesurées et le \
                      contrôle d'impression est réussi. La plaque mesure 60 x 40 x 5 mm, et \
                      les quatre trous sont à 5 mm des bords. Je n'ai rien changé d'autre, et \
                      toutes les vérifications du plan sont bonnes.";
        assert!(is_another(french, english));
        assert!(is_another(
            &"零件已完成，所有检查都通过了。".repeat(6),
            english
        ));
        assert!(!is_another("Voilà.", english));
        for terse in [
            "Done: 60 x 40 x 5 mm.",
            "**Plate:** 60 x 40 x 5 mm. **Holes:** four, M3, clearance fit. **Edges:** 1 mm \
             chamfer at the top. **Checks:** 12 of 12 hold.",
        ] {
            assert!(!is_another(terse, english), "{terse}");
        }
    }
}
