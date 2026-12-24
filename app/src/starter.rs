//! The sounds every new soundboard starts with. Real recordings, see app/starter/SOURCES.md.
pub struct Starter {
    pub name: &'static str,
    pub category: &'static str,
    pub favourite: bool,
    pub data: &'static [u8],
}

macro_rules! starter {
    ($($name:literal $cat:literal $fav:literal),* $(,)?) => {
        pub static STARTER: &[Starter] = &[$(Starter { name: $name, category: $cat, favourite: $fav, data: include_bytes!(concat!("../starter/", $name, ".mp3")) }),*];
    };
}

starter! {
    "Air Horn" "Funny" true,
    "Sad Trombone" "Funny" true,
    "Crickets" "Funny" false,
    "Boing" "Funny" false,
    "Fart" "Funny" false,
    "Correct" "Reactions" false,
    "Wrong Buzzer" "Reactions" false,
    "Applause" "Reactions" true,
    "Crowd Boo" "Reactions" false,
    "Drum Roll" "Dramatic" false,
    "Explosion" "Dramatic" false,
    "Heartbeat" "Dramatic" false,
}
