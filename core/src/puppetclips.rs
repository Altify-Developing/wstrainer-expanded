// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Scenario emotes on plugin puppets. The game does not start scenarios on plugin peds (tested
//! live), so a puppet plays the scenario's own base clip instead: the dictionary
//! `ambient@scenarios@<scenario path>@<female|male>_a@average@base`, clip `base`. Generated from
//! the game's anim dictionary names (openrage/assets: vocabulary.txt, names-text.tsv) for every
//! scenario that actions.rs and dances.rs use; the shortest matching dictionary per sex.

/// (scenario name, female dictionary, male dictionary); "" where the game has none for that sex.
pub const CLIPS: &[(&str, &str, &str)] = &[
    ("dps_lean_railing", "ambient@scenarios@lean@railing@front@female_a@average@base", "ambient@scenarios@lean@railing@front@male_a@average@base"),
    ("dps_lean_railing_onleft", "ambient@scenarios@lean@railing@onleft@female_a@average@base", "ambient@scenarios@lean@railing@onleft@male_a@average@base"),
    ("dps_lean_wall", "ambient@scenarios@lean@wall@back@female_a@average@base", "ambient@scenarios@lean@wall@back@male_a@average@base"),
    ("dps_lean_wall_onleft", "ambient@scenarios@lean@wall@onleft@female_a@average@base", "ambient@scenarios@lean@wall@onleft@male_a@average@base"),
    ("dps_lean_wall_onright", "ambient@scenarios@lean@wall@onright@female_a@average@base", "ambient@scenarios@lean@wall@onright@male_a@average@base"),
    ("kneel_cellphone_camera", "ambient@scenarios@kneel@cellphone@camera@female_a@average@base", "ambient@scenarios@kneel@cellphone@camera@male_a@average@base"),
    ("kneel_inspect", "ambient@scenarios@kneel@inspect@female_a@average@base", "ambient@scenarios@kneel@inspect@male_a@average@base"),
    ("kneel_inspect_ground", "ambient@scenarios@kneel@inspect@ground@female_a@average@base", "ambient@scenarios@kneel@inspect@ground@male_a@average@base"),
    ("kneel_photograph", "", "ambient@scenarios@kneel@photograph@male_a@average@base"),
    ("kneel_pushups_ground", "", "ambient@scenarios@kneel@pushups@ground@male_a@average@base"),
    ("lean_bar_onback_drink", "ambient@scenarios@lean@bar@onback@drink@female_a@average@base", "ambient@scenarios@lean@bar@onback@drink@male_a@average@base"),
    ("lean_booth_dance_twerk", "ambient@scenarios@lean@booth@dance@twerk@female_a@average@base", ""),
    ("lean_railing_dance_twerk", "ambient@scenarios@lean@railing@dance@twerk@female_a@average@base", ""),
    ("lean_railing_front", "ambient@scenarios@lean@railing@front@female_a@average@base", "ambient@scenarios@lean@railing@front@male_a@average@base"),
    ("lean_railing_front_cellphone", "ambient@scenarios@lean@railing@front@cellphone@female_a@average@base", "ambient@scenarios@lean@railing@front@cellphone@male_a@average@base"),
    ("lean_railing_front_dance_sexy", "ambient@scenarios@lean@railing@front@dance@sexy@female_a@average@base", ""),
    ("lean_railing_front_drunk", "ambient@scenarios@lean@railing@front@drunk@female_a@average@base", "ambient@scenarios@lean@railing@front@drunk@male_a@average@base"),
    ("lean_railing_front_smoke", "ambient@scenarios@lean@railing@front@smoke@female_a@average@base", "ambient@scenarios@lean@railing@front@smoke@male_a@average@base"),
    ("lean_railing_onback", "ambient@scenarios@lean@railing@onback@female_a@average@base", "ambient@scenarios@lean@railing@onback@male_a@average@base"),
    ("lean_railing_onback_drink", "ambient@scenarios@lean@railing@onback@drink@female_a@average@base", "ambient@scenarios@lean@railing@onback@drink@male_a@average@base"),
    ("lean_railing_onback_smoke", "ambient@scenarios@lean@railing@onback@smoke@female_a@average@base", "ambient@scenarios@lean@railing@onback@smoke@male_a@average@base"),
    ("lean_railing_onright_drink", "ambient@scenarios@lean@railing@onright@drink@female_a@average@base", "ambient@scenarios@lean@railing@onright@drink@male_a@average@base"),
    ("lean_railing_stretch", "ambient@scenarios@lean@railing@stretch@female_a@average@base", "ambient@scenarios@lean@railing@stretch@male_a@average@base"),
    ("lean_stage_dance_twerk", "ambient@scenarios@lean@stage@dance@twerk@female_a@average@base", ""),
    ("lean_wall_back", "ambient@scenarios@lean@wall@back@female_a@average@base", "ambient@scenarios@lean@wall@back@male_a@average@base"),
    ("lean_wall_back_cellphone", "ambient@scenarios@lean@wall@back@cellphone@female_a@average@base", "ambient@scenarios@lean@wall@back@cellphone@male_a@average@base"),
    ("lean_wall_back_drink", "ambient@scenarios@lean@wall@back@drink@female_a@average@base", "ambient@scenarios@lean@wall@back@drink@male_a@average@base"),
    ("lean_wall_back_gangvibe", "ambient@scenarios@lean@wall@back@gangvibe@female_a@average@base", "ambient@scenarios@lean@wall@back@gangvibe@male_a@average@base"),
    ("lean_wall_back_smoke", "ambient@scenarios@lean@wall@back@smoke@female_a@average@base", "ambient@scenarios@lean@wall@back@smoke@male_a@average@base"),
    ("lean_wall_onleft_smoke", "ambient@scenarios@lean@wall@onleft@smoke@female_a@average@base", "ambient@scenarios@lean@wall@onleft@smoke@male_a@average@base"),
    ("lean_wall_onright_smoke", "ambient@scenarios@lean@wall@onright@smoke@female_a@average@base", "ambient@scenarios@lean@wall@onright@smoke@male_a@average@base"),
    ("lying_beachchair_flat_sunbathe_facedown", "ambient@scenarios@lying@beachchair@flat@sunbathe@facedown@female_a@average@base", "ambient@scenarios@lying@beachchair@flat@sunbathe@facedown@male_a@average@base"),
    ("lying_bench_sleep", "ambient@scenarios@lying@bench@sleep@female_a@average@base", "ambient@scenarios@lying@bench@sleep@male_a@average@base"),
    ("lying_ground_facedown_laptop", "ambient@scenarios@lying@ground@facedown@laptop@female_a@average@base", "ambient@scenarios@lying@ground@facedown@laptop@male_a@average@base"),
    ("lying_ground_onback", "ambient@scenarios@lying@ground@onback@female_a@average@base", "ambient@scenarios@lying@ground@onback@male_a@average@base"),
    ("lying_ground_onback_cellphone", "ambient@scenarios@lying@ground@onback@cellphone@female_a@average@base", "ambient@scenarios@lying@ground@onback@cellphone@male_a@average@base"),
    ("lying_ground_onback_read", "ambient@scenarios@lying@ground@onback@read@female_a@average@base", "ambient@scenarios@lying@ground@onback@read@male_a@average@base"),
    ("lying_ground_onleft", "ambient@scenarios@lying@ground@onleft@female_a@average@base", "ambient@scenarios@lying@ground@onleft@male_a@average@base"),
    ("lying_ground_onleft_read", "ambient@scenarios@lying@ground@onleft@read@female_a@average@base", "ambient@scenarios@lying@ground@onleft@read@male_a@average@base"),
    ("lying_ground_passedout", "ambient@scenarios@lying@ground@passedout@female_a@average@base", "ambient@scenarios@lying@ground@passedout@male_a@average@base"),
    ("lying_ground_situps", "ambient@scenarios@lying@ground@situps@female_a@average@base", "ambient@scenarios@lying@ground@situps@male_a@average@base"),
    ("lying_ground_sunbathe_facedown", "ambient@scenarios@lying@ground@sunbathe@facedown@female_a@average@base", "ambient@scenarios@lying@ground@sunbathe@facedown@male_a@average@base"),
    ("lying_ground_sunbathe_faceup", "ambient@scenarios@lying@ground@sunbathe@faceup@female_a@average@base", "ambient@scenarios@lying@ground@sunbathe@faceup@male_a@average@base"),
    ("lying_plank", "ambient@scenarios@lying@plank@female_a@average@base", "ambient@scenarios@lying@plank@male_a@average@base"),
    ("rsp_lean_wall_back_interested", "ambient@scenarios@lean@wall@back@interested@female_a@average@base", "ambient@scenarios@lean@wall@back@interested@male_a@average@base"),
    ("rsp_stand_wait", "ambient@scenarios@stand@wait@female_a@average@base", "ambient@scenarios@stand@wait@male_a@average@base"),
    ("sit_barstool", "ambient@scenarios@sit@barstool@female_a@average@base", "ambient@scenarios@sit@barstool@male_a@average@base"),
    ("sit_bench", "ambient@scenarios@sit@bench@female_a@average@base", "ambient@scenarios@sit@bench@male_a@average@base"),
    ("sit_bench_bored", "ambient@scenarios@sit@bench@bored@female_a@average@base", "ambient@scenarios@sit@bench@bored@male_a@average@base"),
    ("sit_bench_cellphone", "ambient@scenarios@sit@bench@cellphone@female_a@average@base", "ambient@scenarios@sit@bench@cellphone@male_a@average@base"),
    ("sit_bench_drink", "ambient@scenarios@sit@bench@drink@female_a@average@base", "ambient@scenarios@sit@bench@drink@male_a@average@base"),
    ("sit_chair", "ambient@scenarios@sit@chair@female_a@average@base", "ambient@scenarios@sit@chair@male_a@average@base"),
    ("sit_chair_attable", "ambient@scenarios@sit@chair@attable@female_a@average@base", "ambient@scenarios@sit@chair@attable@male_a@average@base"),
    ("sit_chair_attable_cellphone", "ambient@scenarios@sit@chair@attable@cellphone@female_a@average@base", "ambient@scenarios@sit@chair@attable@cellphone@male_a@average@base"),
    ("sit_chair_attable_drink", "ambient@scenarios@sit@chair@attable@drink@female_a@average@base", "ambient@scenarios@sit@chair@attable@drink@male_a@average@base"),
    ("sit_chair_attable_drink_drunk", "ambient@scenarios@sit@chair@attable@drink@drunk@female_a@average@base", "ambient@scenarios@sit@chair@attable@drink@drunk@male_a@average@base"),
    ("sit_chair_attable_passedout", "ambient@scenarios@sit@chair@attable@passedout@female_a@average@base", "ambient@scenarios@sit@chair@attable@passedout@male_a@average@base"),
    ("sit_chair_attable_wait", "ambient@scenarios@sit@chair@attable@wait@female_a@average@base", "ambient@scenarios@sit@chair@attable@wait@male_a@average@base"),
    ("sit_chair_bored", "ambient@scenarios@sit@chair@bored@female_a@average@base", "ambient@scenarios@sit@chair@bored@male_a@average@base"),
    ("sit_chair_laptop", "ambient@scenarios@sit@chair@laptop@female_a@average@base", "ambient@scenarios@sit@chair@laptop@male_a@average@base"),
    ("sit_chair_passedout", "ambient@scenarios@sit@chair@passedout@female_a@average@base", "ambient@scenarios@sit@chair@passedout@male_a@average@base"),
    ("sit_ground", "ambient@scenarios@sit@ground@female_a@average@base", "ambient@scenarios@sit@ground@male_a@average@base"),
    ("sit_ground_bored", "ambient@scenarios@sit@ground@bored@female_a@average@base", "ambient@scenarios@sit@ground@bored@male_a@average@base"),
    ("sit_ground_cellphone", "ambient@scenarios@sit@ground@cellphone@female_a@average@base", "ambient@scenarios@sit@ground@cellphone@male_a@average@base"),
    ("sit_ground_drink", "ambient@scenarios@sit@ground@drink@female_a@average@base", "ambient@scenarios@sit@ground@drink@male_a@average@base"),
    ("sit_ground_homeless", "ambient@scenarios@sit@ground@homeless@female_a@average@base", "ambient@scenarios@sit@ground@homeless@male_a@average@base"),
    ("sit_ground_meditate", "ambient@scenarios@sit@ground@meditate@female_a@average@base", "ambient@scenarios@sit@ground@meditate@male_a@average@base"),
    ("sit_ground_read_book", "ambient@scenarios@sit@ground@read@book@female_a@average@base", "ambient@scenarios@sit@ground@read@book@male_a@average@base"),
    ("sit_ground_smoke", "ambient@scenarios@sit@ground@smoke@female_a@average@base", "ambient@scenarios@sit@ground@smoke@male_a@average@base"),
    ("sit_ground_yoga", "ambient@scenarios@sit@ground@yoga@female_a@average@base", "ambient@scenarios@sit@ground@yoga@male_a@average@base"),
    ("sit_sofa_leftside", "ambient@scenarios@sit@sofa@leftside@female_a@average@base", "ambient@scenarios@sit@sofa@leftside@male_a@average@base"),
    ("sit_sofa_middle", "ambient@scenarios@sit@sofa@middle@female_a@average@base", "ambient@scenarios@sit@sofa@middle@male_a@average@base"),
    ("squat_ground", "ambient@scenarios@squat@ground@female_a@average@base", "ambient@scenarios@squat@ground@male_a@average@base"),
    ("stand", "ambient@scenarios@stand@applysuntanlotion@female_a@average@base", "ambient@scenarios@stand@applysuntanlotion@male_a@average@base"),
    ("stand_armscrossed", "ambient@scenarios@stand@armscrossed@female_a@average@base", "ambient@scenarios@stand@armscrossed@male_a@average@base"),
    ("stand_armscrossed_gangvibe", "", "ambient@scenarios@stand@armscrossed@gangvibe@male_a@average@base"),
    ("stand_armscrossed_gangvibe_smoke", "", "ambient@scenarios@stand@armscrossed@gangvibe@smoke@male_a@average@base"),
    ("stand_basketball_hold", "", "ambient@scenarios@stand@basketball@hold@male_a@average@base"),
    ("stand_binoculars", "", "ambient@scenarios@stand@binoculars@male_a@average@base"),
    ("stand_browse_armscrossed", "ambient@scenarios@stand@browse@armscrossed@female_a@average@base", "ambient@scenarios@stand@browse@armscrossed@male_a@average@base"),
    ("stand_browse_lowshelf", "ambient@scenarios@stand@browse@lowshelf@female_a@average@base", "ambient@scenarios@stand@browse@lowshelf@male_a@average@base"),
    ("stand_browse_table", "ambient@scenarios@stand@browse@table@female_a@average@base", "ambient@scenarios@stand@browse@table@male_a@average@base"),
    ("stand_browse_window", "ambient@scenarios@stand@browse@window@female_a@average@base", "ambient@scenarios@stand@browse@window@male_a@average@base"),
    ("stand_cellphone", "ambient@scenarios@stand@cellphone@female_a@average@base", "ambient@scenarios@stand@cellphone@male_a@average@base"),
    ("stand_cellphone_camera", "ambient@scenarios@stand@cellphone@camera@female_a@average@base", "ambient@scenarios@stand@cellphone@camera@male_a@average@base"),
    ("stand_cellphone_camera_selfie", "ambient@scenarios@stand@cellphone@camera@selfie@female_a@average@base", "ambient@scenarios@stand@cellphone@camera@selfie@male_a@average@base"),
    ("stand_cellphone_gangvibe", "ambient@scenarios@stand@cellphone@gangvibe@female_a@average@base", "ambient@scenarios@stand@cellphone@gangvibe@male_a@average@base"),
    ("stand_cheer", "ambient@scenarios@stand@cheer@female_a@average@base", "ambient@scenarios@stand@cheer@male_a@average@base"),
    ("stand_cheer_drink", "ambient@scenarios@stand@cheer@drink@female_a@average@base", "ambient@scenarios@stand@cheer@drink@male_a@average@base"),
    ("stand_cheer_smoke", "ambient@scenarios@stand@cheer@smoke@female_a@average@base", "ambient@scenarios@stand@cheer@smoke@male_a@average@base"),
    ("stand_clean_bar", "ambient@scenarios@stand@clean@bar@female_a@average@base", "ambient@scenarios@stand@clean@bar@male_a@average@base"),
    ("stand_clean_counter", "", "ambient@scenarios@stand@clean@counter@male_a@average@base"),
    ("stand_counter_browse_glasscase", "ambient@scenarios@stand@counter@browse@glasscase@female_a@average@base", "ambient@scenarios@stand@counter@browse@glasscase@male_a@average@base"),
    ("stand_dance_drunk_med", "ambient@scenarios@stand@dance@drunk@med@female_a@average@base", ""),
    ("stand_dance_hiphop_high", "ambient@scenarios@stand@dance@hiphop@high@female_a@average@base", "ambient@scenarios@stand@dance@hiphop@high@male_a@average@base"),
    ("stand_dance_hiphop_low", "ambient@scenarios@stand@dance@hiphop@low@female_a@average@base", "ambient@scenarios@stand@dance@hiphop@low@male_a@average@base"),
    ("stand_dance_hiphop_med", "ambient@scenarios@stand@dance@hiphop@med@female_a@average@base", "ambient@scenarios@stand@dance@hiphop@med@male_a@average@base"),
    ("stand_dance_hiphop_sexy_low", "ambient@scenarios@stand@dance@hiphop@sexy@low@female_a@average@base", "ambient@scenarios@stand@dance@hiphop@sexy@low@male_a@average@base"),
    ("stand_dance_hiphop_smoke", "ambient@scenarios@stand@dance@hiphop@smoke@female_a@average@base", "ambient@scenarios@stand@dance@hiphop@smoke@male_a@average@base"),
    ("stand_dance_latin_high", "ambient@scenarios@stand@dance@latin@high@female_a@average@base", ""),
    ("stand_dance_latin_low", "ambient@scenarios@stand@dance@latin@low@female_a@average@base", "ambient@scenarios@stand@dance@latin@low@male_a@average@base"),
    ("stand_dance_latin_med", "ambient@scenarios@stand@dance@latin@med@female_a@average@base", "ambient@scenarios@stand@dance@latin@med@male_a@average@base"),
    ("stand_dance_sexy_waiting_dancer", "ambient@scenarios@stand@dance@sexy@waiting@dancer@female_a@average@base", ""),
    ("stand_dance_techno_high", "ambient@scenarios@stand@dance@techno@high@female_a@average@base", "ambient@scenarios@stand@dance@techno@high@male_a@average@base"),
    ("stand_dance_techno_low", "ambient@scenarios@stand@dance@techno@low@female_a@average@base", "ambient@scenarios@stand@dance@techno@low@male_a@average@base"),
    ("stand_dance_techno_med", "ambient@scenarios@stand@dance@techno@med@female_a@average@base", "ambient@scenarios@stand@dance@techno@med@male_a@average@base"),
    ("stand_dance_twerk", "ambient@scenarios@stand@dance@twerk@female_a@average@base", ""),
    ("stand_drink", "ambient@scenarios@stand@drink@female_a@average@base", "ambient@scenarios@stand@drink@male_a@average@base"),
    ("stand_drink_cellphone", "ambient@scenarios@stand@drink@cellphone@female_a@average@base", "ambient@scenarios@stand@drink@cellphone@male_a@average@base"),
    ("stand_drink_drunk", "ambient@scenarios@stand@drink@drunk@female_a@average@base", "ambient@scenarios@stand@drink@drunk@male_a@average@base"),
    ("stand_drink_gangvibe", "", "ambient@scenarios@stand@drink@gangvibe@male_a@average@base"),
    ("stand_fishing", "", "ambient@scenarios@stand@fishing@male_a@average@base"),
    ("stand_generic", "ambient@scenarios@stand@generic@female_a@average@base", "ambient@scenarios@stand@generic@male_a@average@base"),
    ("stand_generic_gangvibe", "ambient@scenarios@stand@generic@gangvibe@female_a@average@base", "ambient@scenarios@stand@generic@gangvibe@male_a@average@base"),
    ("stand_guard_rifle", "", "ambient@scenarios@stand@guard@rifle@male_a@average@base"),
    ("stand_guard_rifle_bored", "", "ambient@scenarios@stand@guard@rifle@bored@male_a@average@base"),
    ("stand_guard_unarmed", "", "ambient@scenarios@stand@guard@unarmed@male_a@average@base"),
    ("stand_inspect", "ambient@scenarios@stand@inspect@female_a@average@base", "ambient@scenarios@stand@inspect@male_a@average@base"),
    ("stand_pee", "", "ambient@scenarios@stand@pee@male_a@average@base"),
    ("stand_police_guard", "ambient@scenarios@stand@police@guard@female_a@average@base", "ambient@scenarios@stand@police@guard@male_a@average@base"),
    ("stand_read_magazine", "ambient@scenarios@stand@read@magazine@female_a@average@base", "ambient@scenarios@stand@read@magazine@male_a@average@base"),
    ("stand_smoke", "ambient@scenarios@stand@smoke@female_a@average@base", "ambient@scenarios@stand@smoke@male_a@average@base"),
    ("stand_smoke_drunk", "ambient@scenarios@stand@smoke@drunk@female_a@average@base", "ambient@scenarios@stand@smoke@drunk@male_a@average@base"),
    ("stand_smoke_gangvibe", "", "ambient@scenarios@stand@smoke@gangvibe@male_a@average@base"),
    ("stand_squats", "", "ambient@scenarios@stand@squats@male_a@average@base"),
    ("stand_stretch", "ambient@scenarios@stand@stretch@female_a@average@base", "ambient@scenarios@stand@stretch@arms@male_a@average@base"),
    ("stand_stretch_arms", "", "ambient@scenarios@stand@stretch@arms@male_a@average@base"),
    ("stand_tablet", "", "ambient@scenarios@stand@tablet@male_a@average@base"),
    ("stand_wait", "ambient@scenarios@stand@wait@female_a@average@base", "ambient@scenarios@stand@wait@male_a@average@base"),
    ("vehicle_exterior_car_lean_backonsidepanel", "ambient@scenarios@vehicle@exterior@car@lean@backonsidepanel@female_a@average@base", "ambient@scenarios@vehicle@exterior@car@lean@backonsidepanel@male_a@average@base"),
];

/// The base clip dictionary standing in for scenario `hash` on a ped of this sex (the other sex's
/// when this one has none); None for a scenario without one.
pub fn clip_dict(hash: u32, male: bool) -> Option<&'static str> {
    let (_, f, m) = CLIPS.iter().find(|e| crate::actions::joaat(e.0) == hash)?;
    let (a, b) = if male { (m, f) } else { (f, m) };
    [*a, *b].into_iter().find(|d| !d.is_empty())
}

/// Lying and sitting on the ground: played on the ground (the clip has no chair or bed under it).
pub fn on_ground(dict: &str) -> bool {
    dict.contains("@lying@ground@") || dict.contains("@sit@ground@") || dict.contains("@squat@") || dict.contains("@kneel@")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scenario_of_the_lists_has_a_clip_but_two() {
        assert!(CLIPS.len() >= 125);
        for (s, f, m) in CLIPS {
            assert!(!f.is_empty() || !m.is_empty(), "{s}");
            for d in [f, m].into_iter().filter(|d| !d.is_empty()) {
                assert!(d.starts_with("ambient@scenarios@") && d.ends_with("@base"), "{s}: {d}");
            }
        }
        let smoke = crate::actions::joaat("stand_smoke");
        assert_eq!(clip_dict(smoke, false), Some("ambient@scenarios@stand@smoke@female_a@average@base"));
        assert_eq!(clip_dict(smoke, true), Some("ambient@scenarios@stand@smoke@male_a@average@base"));
        // twerk has no male clip: the female one
        assert!(clip_dict(crate::actions::joaat("stand_dance_twerk"), true).is_some_and(|d| d.contains("female_a")));
        assert_eq!(clip_dict(crate::actions::joaat("teeter"), true), None);
        assert!(on_ground("ambient@scenarios@lying@ground@onleft@female_a@average@base"));
    }
}
