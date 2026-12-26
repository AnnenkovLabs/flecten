//! What people write reaches the published term they mean, and no other word does.

use fl_base::testing::temp_dir;
use fl_context::dictionary::*;
use fl_proto::dictionary::DictionaryRecord;

fn published() -> Vec<DictionaryRecord> {
    PublicDictionary::new(&temp_dir()).snapshot().entries
}

fn found(prompt: &str, entries: &[DictionaryRecord]) -> Vec<String> {
    let found = match_dictionary(prompt, entries).into_iter();
    found.map(|found| found.entry.id).collect()
}

/// A term, what names it and what does not.
type Case = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

#[test]
fn every_way_to_say_a_term_finds_it() {
    let cases: [Case; 5] = [
        (
            "video-edit",
            &[
                "Сделай красивый эдит",
                "Эти эдиты просто шикарны",
                "Вайб как у Злуши в прайме",
                "zlusha",
                "Красивий едіт під музику",
                "Make a TikTok edit with velocity",
                "High-craft AE edit",
                "velocity edit with Twixtor",
                "3D car edit for Reels",
                "fan edit",
            ],
            &[
                "Edit src/app.ts",
                "Please edit the config file",
                "Open the text editor",
                "Apply this code edit",
                "editing a JSON schema",
            ],
        ),
        (
            "funk-phonk",
            &[
                "Funk",
                "Brazilian Phonk",
                "Brazilian Funk",
                "Поставь фанк для эдита",
                "Напиши бит в стиле бразильский фонк",
                "Montagem",
                "монтажем",
                "MTG funk",
                "Montacraft",
                "монтакрафт",
                "Minecraft Phonk",
                "Automotivo",
                "Mandelão",
                "манделао",
                "Bruxaria",
                "Krushfunk",
                "Mega Funk",
                "Submundo",
                "Ritmadinha",
                "Jumpstyle Funk",
                "Funk Rave",
                "Funk Proibidão",
                "Slowed + Reverb",
                "супер слоуд",
                "ультра слоуд",
                "фанк рок версия",
                "metal funk",
                "басс буст фанк",
            ],
            &["function", "functional", "MTG deck", "defunkt", "skunk"],
        ),
        (
            "liminal-dreamcore-music",
            &[
                "Dreamcore",
                "7 Weeks 3 Days (Dreamcore Version)",
                "7 Weeks 3 Days (Backrooms Version)",
                "liminal music",
                "liminal ambient",
                "Weirdcore music",
                "Poolrooms ambient",
                "Mallsoft",
                "Добавь лиминальные песни в плейлист",
                "Хочу дримкор атмосферу",
                "бэкрумс версия трека",
                "музыка пулрумс",
                "вірдкор і дрімкор",
                "лімінальна музика",
            ],
            &["dream", "dreams", "limit", "back", "core", "mall"],
        ),
        (
            "brainrot",
            &[
                "Brainrot",
                "brain rot",
                "brain-rot",
                "brainrots",
                "Italian Brainrot",
                "Steal a Brainrot",
                "Это чистый брейнрот",
                "Не делай бреинрот",
                "Конвейерные бреинроты в роблоксе",
                "Итальянские брейнроты в рилзах",
                "Це якийсь бреінрот",
                "видосы с баллериной капучиной",
                "балерина капучина",
                "траллалело тралала",
                "Tralalero Tralala",
                "Bombardiro Crocodilo",
                "Tung Tung Tung Sahur",
                "Cappuccino Assassino",
                "брр брр патапим",
                "шимпанзини бананини",
                "икфшткще",
                "brainrott",
            ],
            &["brain", "rotten", "brainstorm", "rotary"],
        ),
        (
            "oh-my-pi",
            &[
                "Oh My Pi",
                "OH MY PI",
                "OhMyPi",
                "oh-my-pi",
                "oh‑my‑pi",
                "oh\nmy\tpi",
                "Ｏｈ　Ｍｙ　Ｐｉ",
                "OMP",
                "O M P",
                "О М П",
                "о-май-пай",
                "охмайпай",
                "оумайпай",
                "оймайпай",
                "омайпи",
                "охмайпи",
                "оумайпи",
                "Сравни харнессы омп и Pi",
                "Работаю в /projects/oh-my-pi",
                "https://omp.sh",
                "@oh-my-pi/pi-coding-agent",
            ],
            &[
                "Oh My Posh",
                "oh-my-posh init pwsh",
                "ох май пош",
                "OpenMP",
                "OMP_NUM_THREADS=4",
                "component",
                "compile",
                "prompt",
                "preOhMyPiSuffix",
            ],
        ),
    ];
    let entries = published();
    for (id, named, other) in cases {
        for prompt in named {
            assert!(
                found(prompt, &entries).iter().any(|hit| hit == id),
                "{id}: {prompt}"
            );
        }
        for prompt in other {
            assert!(
                !found(prompt, &entries).iter().any(|hit| hit == id),
                "{id}: {prompt}"
            );
        }
    }
    for (prompt, id) in [
        (
            "We are hitting context rot on long sessions",
            "mera-tw5eb01b68",
        ),
        ("This PR is AI slop", "mera-tw4b4c314f"),
        ("Убери этот слопный дизайн и нейрослоп", "mera-tw4b4c314f"),
        ("Avoid UI slop and AI design slop", "mera-tw4b4c314f"),
        ("ликвид гласс", "liquid-glass"),
        ("Liquid\nGlass", "liquid-glass"),
        ("дшйгшв пдфіі", "liquid-glass"),
        ("вайбкодинга", "vibe-coding"),
        ("вайб-кодинг", "vibe-coding"),
        ("вайб кодинг", "vibe-coding"),
        ("вайбкодінгом", "vibe-coding"),
        ("Use мшиусщвштп", "vibe-coding"),
    ] {
        assert_eq!(found(prompt, &entries), [id], "{prompt}");
    }
    for prompt in [
        "vibecodingness",
        "preLiquidGlassSuffix",
        "Liquid. Glass",
        "quiet programming",
    ] {
        assert!(found(prompt, &entries).is_empty(), "{prompt}");
    }
}

#[test]
fn a_name_in_mixed_scripts_is_found_with_every_separator() {
    let entries = published();
    let term = entries
        .iter()
        .find(|entry| entry.id == "oh-my-pi")
        .expect("the term");
    for alias in &term.aliases {
        assert!(found(alias, &entries).contains(&term.id), "{alias}");
    }
    for first in ["о", "оу", "ох", "oh", "o"] {
        for middle in ["my", "май", "маи", "ма"] {
            for last in ["пай", "паи", "пи", "pi"] {
                for separator in [" ", "-", ""] {
                    let prompt = [first, middle, last].join(separator);
                    assert!(found(&prompt, &entries).contains(&term.id), "{prompt}");
                }
            }
        }
    }
}

#[test]
fn an_imported_term_names_its_source_and_what_it_is_not() {
    let entries = published();
    let imported: Vec<_> = entries
        .iter()
        .filter(|entry| entry.id.starts_with("mera-"))
        .collect();
    assert!(!imported.is_empty());
    for entry in imported {
        assert!(
            !entry.sources.is_empty() && entry.clarification.is_some(),
            "{}",
            entry.id
        );
    }
}
