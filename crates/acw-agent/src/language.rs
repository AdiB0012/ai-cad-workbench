//! The language the user writes in, as the app tells the model (F-201).
//!
//! A turn that starts with a click has no words of the user: the approval
//! of a plan and the answers to questions reach the model as notes of the
//! app, in English. A build then goes on for many calls whose results are
//! English too, and in two real runs a model came out of it answering an
//! English request in German. Once it answered a typed English message in
//! German, with nothing German in what it read (ACW-224). So the message of
//! each turn ends with a note on the language the user writes in: a fact,
//! where the instructions alone left it to be guessed.
//!
//! The app names a language only when it is sure, by small words that
//! nearly every sentence has and other languages do not. It knows the two
//! the window speaks (NF-19). For any other, and for a request that leaves a
//! doubt, the note repeats how the user's message begins, unless it stands
//! right below it, and the model knows the language by that. A wrong name
//! would turn the answers into the wrong language, so a doubt names none,
//! and right below a message the note names none the message does not lean
//! to, whatever the ones before it were in.

use std::collections::BTreeSet;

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

    /// Small words that tell it. One that is as common in another language
    /// is left out, however common: "are" is Romanian too, "has" Spanish,
    /// "have" and "der" Danish, "das" Portuguese, "ich" Polish, "bei"
    /// Italian, "ein" Norwegian, and "wie" and "beide" Dutch.
    fn small_words(self) -> &'static [&'static str] {
        match self {
            Self::English => &[
                "the", "and", "with", "this", "that", "these", "those", "it", "its", "from",
                "which", "each", "should", "would", "could", "does", "make", "please", "both",
                "into", "they", "their", "them", "there", "where", "when", "what", "why", "how",
                "you", "your", "not", "then",
            ],
            Self::German => &[
                "und", "ist", "eine", "einen", "einem", "einer", "eines", "nicht", "auf", "für",
                "von", "zu", "zum", "zur", "sich", "soll", "sollen", "mich", "bitte", "mach",
                "auch", "oder", "sind", "wird", "nur", "jetzt", "kein", "keine", "diese", "dieser",
                "dieses", "durch", "über", "unter",
            ],
        }
    }

    /// The other ones the app can tell.
    fn others(self) -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(move |&other| other != self)
    }
}

/// How much of a text counts, in characters: its start says which language
/// it is in.
const READ: usize = 4_000;

/// How many letters a message has at least, in bytes, before a note may
/// repeat it: about three words. "ok" and "yes please" have fewer. A word of
/// Chinese has fewer letters than an English one, but about as many bytes.
const ENOUGH: usize = 12;

/// How much of the user's message a note repeats at most, in characters.
const QUOTED: usize = 120;

/// The words of `text`, as far as they count: numbers, signs and single
/// letters, such as the x between two sizes, are none.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|word| word.chars().nth(1).is_some())
}

/// The words of `text` that can tell its language. One with a capital letter
/// within a sentence cannot: it is part of a name or of what goes on a part,
/// such as "The Falcon", which stays as it is in every language.
fn telling(text: &str) -> impl Iterator<Item = &str> {
    text.split(['.', '!', '?', '\n']).flat_map(|sentence| {
        words(sentence)
            .enumerate()
            .filter(|(n, word)| *n == 0 || word.starts_with(char::is_lowercase))
            .map(|(_, word)| word)
    })
}

/// The small words of a language in a text.
struct Hits {
    /// How many there are.
    all: usize,
    /// How many different ones. A single word may mean something else in
    /// another language, or be a name.
    different: usize,
}

fn hits(text: &str, language: Language) -> Hits {
    let small = language.small_words();
    let found: Vec<String> = telling(text)
        .map(str::to_lowercase)
        .filter(|word| small.contains(&word.as_str()))
        .collect();
    Hits {
        all: found.len(),
        different: found.iter().collect::<BTreeSet<_>>().len(),
    }
}

/// The start of `text` without what stands between quotation marks: a line
/// from a datasheet or a message of an error is not in the user's words. A
/// mark that never closes, such as one for inches, quotes nothing.
fn unquoted(text: &str) -> String {
    let mut own = String::new();
    let mut quote: Option<(char, String)> = None;
    for c in text.chars().take(READ) {
        quote = match quote {
            Some((mark, _)) if closes(mark, c) => None,
            Some((mark, mut kept)) => {
                kept.push(c);
                Some((mark, kept))
            }
            None if matches!(c, '"' | '„' | '“' | '«') => {
                own.push(' ');
                Some((c, String::new()))
            }
            None => {
                own.push(c);
                None
            }
        };
    }
    if let Some((_, kept)) = quote {
        own.push_str(&kept);
    }
    own
}

/// Whether `c` ends a quote that `mark` began.
fn closes(mark: char, c: char) -> bool {
    match mark {
        '„' => matches!(c, '“' | '”'),
        '“' => c == '”',
        '«' => c == '»',
        _ => c == mark,
    }
}

/// How `text` begins: its first sentence or line of three words or more. A
/// mark within a number, such as 1:7 or 1.5, ends no sentence.
fn beginning(text: &str) -> &str {
    text.match_indices(['.', '!', '?', ':', '\n'])
        .filter(|(at, mark)| {
            let next = text[at + mark.len()..].chars().next();
            *mark == "\n" || next.is_none_or(char::is_whitespace)
        })
        .take(20)
        .map(|(at, _)| &text[..at])
        .find(|start| words(start).nth(2).is_some())
        .unwrap_or(text)
}

/// The language that the small words of `text` point to: two different ones
/// at least, and four times as many as of another one.
fn told_by_words(text: &str) -> Option<Language> {
    Language::ALL.into_iter().find(|&language| {
        let own = hits(text, language);
        own.different >= 2
            && language
                .others()
                .all(|other| own.all >= 4 * hits(text, other).all)
    })
}

/// Whether `language` has enough small words in `text` for its length: one
/// word in six, and one in the first sentence, since what follows may be
/// pasted.
fn fills(text: &str, language: Language) -> bool {
    6 * hits(text, language).all >= words(text).count() && hits(beginning(text), language).all > 0
}

/// The language `text` most likely is in, for a result to say. The model
/// hears of a language only when the app is sure ([`of`]).
pub fn likely(text: &str) -> Option<Language> {
    told_by_words(&unquoted(text))
}

/// The language the user's message `text` is in, when the app is sure: its
/// small words tell it, and there are enough of them.
pub fn of(text: &str) -> Option<Language> {
    let text = unquoted(text);
    told_by_words(&text).filter(|&language| fills(&text, language))
}

/// Whether the model's reply `text` is in another language than `language`:
/// its small words tell another one, or most of it is not in Latin letters.
/// In doubt it is not. So a reply in, say, French goes unnoticed, but a list
/// of sizes with hardly a small word does not count as one.
pub fn is_another(text: &str, language: Language) -> bool {
    let text = unquoted(text);
    let (latin, foreign): (Vec<char>, Vec<char>) = words(&text)
        .flat_map(str::chars)
        .partition(|c| matches!(c, '\0'..='\u{24f}' | '\u{1e00}'..='\u{1eff}'));
    told_by_words(&text).is_some_and(|told| told != language) || foreign.len() > latin.len()
}

/// The bytes the words of `text` take.
fn letters(text: &str) -> usize {
    words(text).map(str::len).sum()
}

/// Whether a message that leaves a doubt points to `language` all the same:
/// it has enough small words of it, be it a single one, and none of another.
/// "Round the edges" is too little to name a language by itself, but enough
/// where the user wrote that one before.
fn leans_to(text: &str, language: Language) -> bool {
    let text = unquoted(text);
    fills(&text, language) && language.others().all(|other| hits(&text, other).all == 0)
}

/// What a note of the app says about the user's language, from what the user
/// wrote themselves, the newest first. A message that leaves a doubt gives
/// way to an earlier one in the language it leans to. `None` when the user
/// wrote no words at all, such as an image alone.
///
/// `below`: the note stands right after the newest message, as it does after
/// a click otherwise. Then it does not repeat that message, and names no
/// language that message does not lean to, however short it is: "Why?" after
/// a request in German is no German. After a click, one of a word or two,
/// such as "ok", gives way to any earlier one.
pub(crate) fn told(messages: impl Iterator<Item = String>, below: bool) -> Option<String> {
    let mut doubt: Option<(usize, String)> = None;
    let above = |n: usize| below && n == 0;
    // Whether a message in doubt gives way only to a language it leans to.
    let holds = |n: usize, text: &str| above(n) || letters(text) >= ENOUGH;
    for (n, text) in messages.enumerate() {
        let newer = doubt.as_ref().filter(|(n, newer)| holds(*n, newer));
        if let Some(language) = of(&text) {
            if newer.is_some_and(|(_, newer)| !leans_to(newer, language)) {
                break;
            }
            let name = language.name();
            return Some(format!(
                "The user writes in {name}. Write in {name} whatever they will read, unless they \
                 asked for another language."
            ));
        }
        let has_words = letters(&text) > 0;
        if newer.is_none() && has_words && (doubt.is_none() || holds(n, &text)) {
            doubt = Some((n, text));
        }
    }
    doubt.map(|(n, text)| {
        if above(n) {
            format!("{OWN_WORDS}.")
        } else {
            repeated(&text)
        }
    })
}

/// What a note says when the app is not sure of the language.
const OWN_WORDS: &str = "Write whatever the user will read in the language of their own words, \
                         unless they asked for another";

/// The note that repeats how the user's message `text` begins. The words
/// stand as a JSON string on one line, so they cannot pass for the app's.
fn repeated(text: &str) -> String {
    // Words enough to fill it, however short they are.
    let line: Vec<&str> = text.split_whitespace().take(QUOTED).collect();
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
    format!("{OWN_WORDS}: {}", serde_json::Value::from(begins))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told_of(messages: &[&str]) -> String {
        told(messages.iter().map(|m| (*m).to_string()), false).unwrap()
    }

    /// The note right below the newest message.
    fn below(messages: &[&str]) -> Option<String> {
        told(messages.iter().map(|m| (*m).to_string()), true)
    }

    #[test]
    fn a_request_says_which_language_it_is_in() {
        for text in [
            "Make it 5 mm thicker",
            "Make a plate of 60 x 40 x 5 mm with four M3 holes, 5 mm from the edges.",
            "The hole is too tight. Make that one wider, please.",
            "I want to build a car in 1:7 with an electric motor. Plan it, please.",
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
            "Zrób płytkę dla silników i ich śrub, z otworami na ich wały.",
            "Urob dosku pre motory a ich skrutky, s otvormi pre ich osi.",
            "Arrotonda i bordi, dei bei bordi, e fai i fori nei bei angoli.",
            "Lag ein plate med eit hol, og ein til som passar, og ein som er tjukkare.",
            "Kijk wie de plaat houdt. Beide gaten werden te groot, beiden moeten 5 mm zijn.",
            "Kenarlardan 5 mm uzakta dört delikli bir plaka yap ve köşeleri yuvarla.",
            "Сделай пластину 60 x 40 x 5 мм с четырьмя отверстиями M3.",
            "做一块 60 x 40 x 5 mm 的板，四个 M3 孔，并把角倒圆。",
            // The words that go on a part are not the user's, also without
            // quotation marks.
            "Grave le texte Make It sur le couvercle de la boîte.",
            "Grave Make It And Break It sur la boîte.",
            "ok",
            "60 x 40 x 5 mm, 4x M3",
            "",
        ] {
            assert_eq!(of(text), None, "{text}");
        }
        // Nor is one with both of them.
        assert_eq!(of("Make the plate thicker, und bitte auf 5 mm."), None);
    }

    /// What a user pastes is not in their words, with quotation marks or
    /// without.
    #[test]
    fn a_pasted_text_does_not_name_the_language() {
        let sheet = "The servo is 40 mm long and 20 mm wide. It has two ears with holes, and the \
                     shaft sits 10 mm from the end. Make sure that there is room for the cable.";
        for (open, close) in [("\"", "\""), ("„", "“"), ("“", "”"), ("«", "»"), ("\n", "")]
        {
            let asks = format!("Passt der rein? Im Datenblatt steht: {open}{sheet}{close}");
            assert_eq!(of(&asks), None, "{asks}");
        }
        assert_eq!(of(&format!("Passt der rein?\n{sheet}")), None);
        let both = format!("Passt der auf die Platte, und ist er zu lang? „{sheet}“");
        assert_eq!(of(&both), Some(Language::German));
        // A mark for inches opens a quote that never ends.
        let inches = "Make the 1/4\" hole wider, and move it to the edge.";
        assert_eq!(of(inches), Some(Language::English));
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
        // One that points to a language is none of another one, however sure
        // that is.
        assert_eq!(
            told_of(&["Mach die Platte dicker", "Make the plate thicker."]),
            format!(r#"{said}"Mach die Platte dicker""#)
        );
        // A single small word is no proof.
        assert_eq!(
            told_of(&["Round the edges", "ok"]),
            format!(r#"{said}"Round the edges""#)
        );
        // Too short to be sure, but all there is.
        assert_eq!(told_of(&["Round edges"]), format!(r#"{said}"Round edges""#));
        assert_eq!(told(std::iter::empty(), false), None);
        let sizes = ["60 x 40 x 5", "?"].map(String::from);
        assert_eq!(told(sizes.into_iter(), false), None);
    }

    /// Most short requests have one small word, "the". It names the language
    /// where the user wrote it before.
    #[test]
    fn a_message_in_doubt_goes_by_an_earlier_one_in_the_language_it_leans_to() {
        let (en, de) = ("Make the plate thicker.", "Mach bitte eine Platte.");
        let (english, german) = (told_of(&[en]), told_of(&[de]));
        assert_eq!(told_of(&["Export the plate as STL.", en]), english);
        assert_eq!(told_of(&["Runde die Ecken auf 3 mm", de]), german);
        // Also past others in doubt, one in another language included.
        let french = "Rends la plaque plus épaisse.";
        let between = ["Export the plate as STL.", "Round corners", french, en];
        assert_eq!(told_of(&between), english);
        // Not with a word of another language, nor without any, nor when the
        // word stands in what may be pasted.
        for text in [
            "Export the plate, bitte",
            "Export plate as STL",
            "Passt der Motor rein?\nThe shaft: 5 mm",
        ] {
            assert!(!told_of(&[text, en]).contains("English"), "{text}");
        }
        assert!(told_of(&["Export the plate as STL.", de]).contains("Export"));
        // Nor when it belongs to a name or to what goes on the part, or is
        // one among many others.
        for text in [
            "Grave le texte The Falcon sur le couvercle de la boîte.",
            "Ajoute le logo The North Face sur la face avant de la boîte, centré, avec une \
             profondeur de un millimètre",
            "Skriv ordet The Beast på locket",
            "Grabe la palabra The Rock en la tapa",
            "Grave the falcon sur le couvercle de la boîte",
        ] {
            assert!(!told_of(&[text, en]).contains("English"), "{text}");
            assert_eq!(below(&[text, en]), Some(format!("{OWN_WORDS}.")), "{text}");
        }
        assert!(!told_of(&["Engrave Zur Post", de]).contains("German"));
    }

    /// A few words may be in any language, whatever the ones before were in.
    #[test]
    fn a_note_below_a_few_words_names_no_language_they_do_not_lean_to() {
        let (en, de) = ("Make a plate with four holes.", "Mach bitte eine Platte.");
        let unnamed = Some(format!("{OWN_WORDS}."));
        for text in [
            "Why?",
            "And now?",
            "What now?",
            "Round it",
            "In English",
            "ok",
        ] {
            assert_eq!(below(&[text, de]), unnamed, "{text}");
        }
        for text in ["Warum?", "Danke dir", "Merci, oui", "Sí, vale", "ok"] {
            assert_eq!(below(&[text, en]), unnamed, "{text}");
        }
        // Two small words name their own language.
        assert_eq!(below(&["Why not?", de]), below(&[en]));
        // One that leans to the language of the earlier one has its name.
        assert_eq!(below(&["Why?", en]), below(&[en]));
        assert_eq!(below(&["Jetzt runden", de]), below(&[de]));
        // One without words says nothing against it, and a click has none.
        for text in ["", "60 x 40 x 5", "?"] {
            assert_eq!(below(&[text, de]), below(&[de]), "{text}");
        }
        assert_eq!(told_of(&["Why?", de]), told_of(&[de]));
    }

    /// The words are right there, so only the ones of an earlier message
    /// are repeated.
    #[test]
    fn a_note_below_a_message_does_not_repeat_it() {
        let unnamed = "Write whatever the user will read in the language of their own words, \
                       unless they asked for another";
        let french = "Rends la plaque plus épaisse.";
        for messages in [&[french, "Make the plate thicker."][..], &["Why?", "ok"]] {
            assert_eq!(below(messages), Some(format!("{unnamed}.")), "{messages:?}");
        }
        assert_eq!(
            below(&["", french]),
            Some(format!(r#"{unnamed}: "{french}""#))
        );
        // Where the app is sure, the note names the language as after a click.
        for messages in [&["Make the plate thicker."][..], &["", "Make it thicker."]] {
            assert_eq!(below(messages), Some(told_of(messages)), "{messages:?}");
        }
        assert_eq!(below(&["60 x 40 x 5"]), None);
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
    fn a_reply_in_another_language_is_noticed_and_a_terse_one_is_not() {
        let (english, german) = (Language::English, Language::German);
        let reply = "Ich habe das Teil gebaut. Die Maße sind gemessen, und es ist 5 mm hoch.";
        assert!(is_another(reply, english));
        assert!(!is_another(reply, german));
        assert!(is_another(
            "The part is built, and the checks hold.",
            german
        ));
        // The app cannot name this one, and it is not in Latin letters.
        assert!(is_another("零件已完成，所有检查都通过了。M3 孔。", english));
        assert!(!is_another("Voilà.", english));
        // A summary in fragments, as a model writes one, has no small word.
        let terse = "All done. Changed: bearing seat 6900, steering arm 30 mm. Verification: 14/14 \
                     passed, wall thickness fine, overhang warning gone, default fit table P1S PLA \
                     still uncalibrated, print flat, supports unnecessary, mass 23 g, previous \
                     print record now outdated.";
        assert!(!is_another(terse, english));
        let knapp = "Fertig. Geändert: Lagersitz 6900, Lenkarm 30 mm. Prüfung: 14/14 bestanden, \
                     Wandstärke gut, Überhang behoben, Passungstabelle P1S PLA unkalibriert, \
                     Druck flach, ohne Stützen, Masse 23 g, letzter Druck veraltet.";
        assert!(!is_another(knapp, german));
        // Words the user gave a part do not count when they are quoted.
        assert!(!is_another(
            "Renamed: \"Halter für die Achse und das Rad\".",
            english
        ));
        assert!(!is_another("", english));
    }
}
