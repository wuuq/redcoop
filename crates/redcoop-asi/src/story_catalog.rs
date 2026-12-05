use redcoop_protocol::{JoaatHash, joaat};

#[derive(Debug, Clone, Copy)]
pub struct StoryMissionEntry {
    pub chapter: u8,
    pub script_name: &'static str,
    pub intro_script: &'static str,
    pub display_title: &'static str,
    pub hash: JoaatHash,
    pub intro_hash: JoaatHash,
    /// Representative RDR2 scripted conversation roots for ride-alongs and mission dialogue polling.
    pub convo_roots: &'static [&'static str],
}

const fn entry(
    chapter: u8,
    script_name: &'static str,
    intro_script: &'static str,
    display_title: &'static str,
    convo_roots: &'static [&'static str],
) -> StoryMissionEntry {
    StoryMissionEntry {
        chapter,
        script_name,
        intro_script,
        display_title,
        hash: joaat(script_name),
        intro_hash: if intro_script.is_empty() { 0 } else { joaat(intro_script) },
        convo_roots,
    }
}

/// Core RDR2 story campaign missions with intro scripts (blocked on Guests to prevent double-NPC
/// collision) and scripted conversation roots for lockstep ride-along dialogue mirroring.
pub const STORY_MISSIONS: &[StoryMissionEntry] = &[
    // Chapter 1: Colter
    entry(1, "winter1", "winter1_intro", "Outlaws from the West", &["WNT1_RIDING", "WNT1_BARN", "WNT1_RETURN"]),
    entry(1, "winter2", "winter2_intro", "Enter, Pursued by a Memory", &["WNT2_RIDE", "WNT2_WOLVES", "WNT2_RETURN"]),
    entry(1, "winter4", "winter4_intro", "Who the Hell is Leviticus Cornwall?", &["WNT4_RIDE", "WNT4_TRAIN", "WNT4_ESCAPE"]),
    entry(1, "abigail2_1", "abigail2_1_intro", "Old Friends", &["WNT3_RIDE", "WNT3_CAMP", "WNT3_ESCAPE"]),
    entry(1, "mudtown1", "mudtown1_intro", "Eastward Bound", &["MUD1_WAGON", "MUD1_WHEEL", "MUD1_CAMP"]),
    // Chapter 2: Horseshoe Overlook
    entry(2, "mudtown2", "mudtown2_intro", "Polite Society, Valentine Style", &["MUD2_WAGON", "MUD2_TOWN", "MUD2_RETURN"]),
    entry(2, "mudtown3", "mudtown3_intro", "Americans at Rest", &["MUD3_SALOON", "MUD3_FIGHT"]),
    entry(2, "mudtown3b", "mudtown3b_intro", "Exit Pursued by a Bruised Ego", &["MUD3B_RIDE", "MUD3B_HUNT", "MUD3B_BEAR"]),
    entry(2, "mudtown4", "mudtown4_intro", "A Quiet Time", &["MUD4_RIDE", "MUD4_LENNY"]),
    entry(2, "mudtown5", "mudtown5_intro", "Blessed are the Meek?", &["MUD5_JAIL", "MUD5_ESCAPE"]),
    entry(2, "utopia1", "utopia1_intro", "Pouring Forth Oil", &["UTO1_RIDE", "UTO1_TRAIN"]),
    entry(2, "utopia2", "utopia2_intro", "A Fisher of Men", &["UTO2_RIDE", "UTO2_RIVER"]),
    entry(2, "gang1", "gang1_intro", "The Sheep and the Goats", &["GNG1_RIDE", "GNG1_HERD", "GNG1_ESCAPE"]),
    entry(2, "gang2", "gang2_intro", "A Strange Kindness", &["GNG2_RIDE", "GNG2_CAMP"]),
    // Chapter 3: Clemens Point
    entry(3, "braithwaites1", "braithwaites1_intro", "The New South", &["BRT1_RIDE", "BRT1_FISH"]),
    entry(3, "braithwaites2", "braithwaites2_intro", "Advertising, the New American Art", &["BRT2_RIDE", "BRT2_SALOON"]),
    entry(3, "braithwaites3", "braithwaites3_intro", "Blood Feuds, Ancient and Modern", &["BRT3_RIDE", "BRT3_MANOR"]),
    entry(3, "grays1", "grays1_intro", "The Course of True Love", &["GRY1_RIDE", "GRY1_LETTER"]),
    entry(3, "grays2", "grays2_intro", "Horse Flesh for Dinner", &["GRY2_RIDE", "GRY2_STABLES"]),
    entry(3, "grays3", "grays3_intro", "A Short Walk in a Pretty Town", &["GRY3_WALK", "GRY3_AMBUSH"]),
    entry(3, "gang3", "gang3_intro", "The Battle of Shady Belle", &["GNG3_RIDE", "GNG3_BELLE"]),
    // Chapter 4: Saint Denis
    entry(4, "mob1", "mob1_intro", "The Joys of Civilization", &["MOB1_RIDE", "MOB1_CITY"]),
    entry(4, "mob2", "mob2_intro", "Angelo Bronte, a Man of Honor", &["MOB2_RIDE", "MOB2_GRAVEYARD"]),
    entry(4, "mob3", "mob3_intro", "Urban Pleasures", &["MOB3_TROLLEY", "MOB3_ESCAPE"]),
    entry(4, "mob4", "mob4_intro", "Revenge is a Dish Best Eaten", &["MOB4_BOAT", "MOB4_MANSION"]),
    entry(4, "mob5", "mob5_intro", "Banking, the Old American Art", &["MOB5_RIDE", "MOB5_BANK", "MOB5_ROOF"]),
    // Chapter 5: Guarma
    entry(5, "guarma1", "guarma1_intro", "Welcome to the New World", &["GUA1_WALK", "GUA1_ESCAPE"]),
    entry(5, "guarma2", "guarma2_intro", "Savagery Unleashed", &["GUA2_CAVE", "GUA2_FIGHT"]),
    entry(5, "guarma3", "guarma3_intro", "Hell Hath No Fury", &["GUA3_FORT", "GUA3_SHIP"]),
    entry(5, "fus1", "fus1_intro", "Fleeting Joy", &["FUS1_RIDE", "FUS1_LAKAY"]),
    // Chapter 6: Beaver Hollow
    entry(6, "native1", "native1_intro", "A Fork in the Road", &["NAT1_RIDE"]),
    entry(6, "native2", "native2_intro", "The King's Son", &["NAT2_RIDE", "NAT2_FORT"]),
    entry(6, "native3", "native3_intro", "My Last Boy", &["NAT3_RIDE", "NAT3_OIL"]),
    entry(6, "finale1", "finale1_intro", "Our Best Selves", &["FIN1_RIDE", "FIN1_TRAIN"]),
    entry(6, "finale2", "finale2_intro", "Red Dead Redemption", &["FIN2_RIDE", "FIN2_CAMP", "FIN2_MOUNTAIN"]),
    // Epilogue 1 & 2
    entry(7, "marston1", "marston1_intro", "The Wheel", &["MAR1_WAGON", "MAR1_RANCH"]),
    entry(7, "marston2", "marston2_intro", "Simple Pleasures", &["MAR2_RANCH"]),
    entry(7, "marston4", "marston4_intro", "Jim Milton Rides, Again?", &["MAR4_RIDE", "MAR4_HANGING"]),
    entry(8, "marston7", "marston7_intro", "A New Jerusalem", &["MAR7_BUILD"]),
    entry(8, "marston8", "marston8_intro", "American Venom", &["MAR8_RIDE", "MAR8_MOUNTAIN"]),
];

pub fn lookup_mission(hash: JoaatHash) -> Option<&'static StoryMissionEntry> {
    STORY_MISSIONS.iter().find(|m| m.hash == hash)
}
