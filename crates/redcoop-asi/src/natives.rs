//! Verified Red Dead Redemption 2 (RDR3) Native Function Hashes & Wrappers.
//! Every hash and parameter list is audited against alloc8or's official RDR3 NativeDB PC JSON.

use crate::scripthook::*;
use redcoop_protocol::{JoaatHash, Vec3};
use std::ffi::CString;

pub type Entity = i32;
pub type Ped = i32;
pub type Vehicle = i32;
pub type Blip = i32;
pub type AnimScene = i32;

// --- PLAYER ---
pub const H_PLAYER_ID: u64 = 0x217E9DC48139933D;
pub const H_PLAYER_PED_ID: u64 = 0x096275889B8E0EE0;
pub const H_IS_PLAYER_FREE_AIMING: u64 = 0x936F967D4BE1CE9D;
pub const H_GET_ENTITY_PLAYER_IS_FREE_AIMING_AT: u64 = 0xA6817C110B830EAD;

// --- ENTITY ---
pub const H_GET_ENTITY_MODEL: u64 = 0xDA76A9F39210D365;
pub const H_GET_ENTITY_COORDS: u64 = 0xA86D5F069399F44D;
pub const H_SET_ENTITY_COORDS: u64 = 0x06843DA7060A026B;
pub const H_GET_ENTITY_HEADING: u64 = 0xC230DD956E2F5507;
pub const H_SET_ENTITY_HEADING: u64 = 0xCF2B9C0645C4651B;
pub const H_GET_ENTITY_VELOCITY: u64 = 0x4805D2B1D8CF94A9;
pub const H_SET_ENTITY_VELOCITY: u64 = 0x1C99BB7B6E96D16F;
pub const H_GET_ENTITY_SPEED: u64 = 0xFB6BA510A533DF81;
pub const H_DOES_ENTITY_EXIST: u64 = 0xD42BD6EB2E0F1677;
pub const H_DELETE_ENTITY: u64 = 0x4CD38C78BD19A497;
pub const H_IS_ENTITY_DEAD: u64 = 0x7D5B1F88E7504BBA;
pub const H_IS_ENTITY_A_MISSION_ENTITY: u64 = 0x138190F64DB4BBD1;
pub const H_GET_ENTITY_HEALTH: u64 = 0x82368787EA73C0F7;
pub const H_GET_ENTITY_MAX_HEALTH: u64 = 0x15D757606D170C3C;
pub const H_SET_ENTITY_HEALTH: u64 = 0xAC2767ED8BDFAB15;
pub const H_SET_ENTITY_INVINCIBLE: u64 = 0xA5C38736C426FCB8;
pub const H_SET_ENTITY_VISIBLE: u64 = 0x1794B4FCC84D812F;
pub const H_FREEZE_ENTITY_POSITION: u64 = 0x7D9EFB7AD6B19754;
pub const H_SET_ENTITY_COLLISION: u64 = 0xF66F820909453B8C;

// --- PED ---
pub const H_CREATE_PED: u64 = 0xD49F9B0955C367DE;
pub const H_SET_RANDOM_OUTFIT_VARIATION: u64 = 0x283978A15512B2FE;
pub const H_SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: u64 = 0x9F8AA94D6D97DBF4;
pub const H_IS_PED_HUMAN: u64 = 0xB980061DA992779D;
pub const H_GET_MOUNT: u64 = 0xE7E11B8DCBED1058;
pub const H_IS_PED_ON_MOUNT: u64 = 0x460BC76A0E10655E;
pub const H_SET_PED_ONTO_MOUNT: u64 = 0x028F76B6E78246EB;
pub const H_IS_PED_IN_ANY_VEHICLE: u64 = 0x997ABD671D25CA0B;
pub const H_GET_VEHICLE_PED_IS_IN: u64 = 0x9A9112A0FE9A4713;
pub const H_SET_PED_INTO_VEHICLE: u64 = 0xF75B0D629E1C063D;
pub const H_IS_PED_SHOOTING: u64 = 0x34616828CD07F1A1;
pub const H_IS_PED_RAGDOLL: u64 = 0x47E4E977581C5B55;
pub const H_IS_PED_IN_COMBAT: u64 = 0x4859F1FC66A6278E;
pub const H_APPLY_DAMAGE_TO_PED: u64 = 0x697157CED63F18D4;
pub const H_SET_PED_CAN_RAGDOLL: u64 = 0xB128377056A54E2A;
pub const H_SET_PED_TO_RAGDOLL: u64 = 0xAE99FB955581844A;

// --- VEHICLE ---
pub const H_CREATE_VEHICLE: u64 = 0xAF35D0D2583051B0;

// --- TASK ---
pub const H_TASK_GO_TO_COORD_ANY_MEANS: u64 = 0x5BC448CB78FA3E88;
pub const H_TASK_AIM_GUN_AT_COORD: u64 = 0x6671F3EEC681BDA1;
pub const H_TASK_SHOOT_AT_COORD: u64 = 0x46A6CC01E0826106;
pub const H_TASK_MOUNT_ANIMAL: u64 = 0x92DB0739813C5186;
pub const H_CLEAR_PED_TASKS: u64 = 0xE1EF3C1216AFF2CD;
pub const H_IS_PED_WALKING: u64 = 0xDE4C184B2B9B071A;
pub const H_IS_PED_RUNNING: u64 = 0xC5286FFC176F28A2;
pub const H_IS_PED_SPRINTING: u64 = 0x57E457CD2C0FC168;

// --- STREAMING ---
pub const H_REQUEST_MODEL: u64 = 0xFA28FE3A6246FC30;
pub const H_HAS_MODEL_LOADED: u64 = 0x1283B8B89DD5D1B6;

// --- WEAPON ---
pub const H_GET_CURRENT_PED_WEAPON: u64 = 0x3A87E44BB9A01D54;
pub const H_GIVE_DELAYED_WEAPON_TO_PED: u64 = 0xB282DC6EBD803C75;
pub const H_SET_CURRENT_PED_WEAPON: u64 = 0xADF692B254977C0C;

// --- MAP / BLIP / GPS ---
pub const H_BLIP_ADD_FOR_COORDS: u64 = 0x554D9D53F696D002;
pub const H_BLIP_ADD_FOR_ENTITY: u64 = 0x23F74C2FDA6E7C61;
pub const H_GET_BLIP_FROM_ENTITY: u64 = 0x6D2C41A8BD6D6FD0;
pub const H_DOES_BLIP_EXIST: u64 = 0xCD82FA174080B3B1;
pub const H_GET_BLIP_COORDS: u64 = 0x201C319797BDA603;
pub const H_SET_BLIP_SPRITE: u64 = 0x74F74D3207ED525C;
pub const H_SET_BLIP_NAME: u64 = 0x9CB1A1623062F402;
pub const H_REMOVE_BLIP: u64 = 0xF2C3C9DA47AAA54A;
pub const H_START_GPS_MULTI_ROUTE: u64 = 0x3D3D15AF7BCAAF83;
pub const H_ADD_POINT_TO_GPS_MULTI_ROUTE: u64 = 0x64C59DD6834FA942;
pub const H_SET_GPS_MULTI_ROUTE_RENDER: u64 = 0x4426D65E029A4DC0;
pub const H_CLEAR_GPS_MULTI_ROUTE: u64 = 0x9E0AB9AAEE87CE28;
pub const H_IS_WAYPOINT_ACTIVE: u64 = 0x202B1BBFC6AB5EE4;
pub const H_GET_WAYPOINT_COORDS: u64 = 0x29B30D07C3F7873B;

// --- AUDIO / VOICELINES / SCRIPTED CONVERSATIONS ---
pub const H_PLAY_PED_AMBIENT_SPEECH_NATIVE: u64 = 0x8E04FEDD28D42462;
pub const H_IS_ANY_SPEECH_PLAYING: u64 = 0x729072355FA39EC9;
pub const H_GET_LAST_PLAYED_SPEECH_FOR_PED: u64 = 0x6BFFB7C276866996;
pub const H_IS_SCRIPTED_SPEECH_PLAYING: u64 = 0xCC9AA18DCC7084F4;
pub const H_IS_ANY_CONVERSATION_PLAYING: u64 = 0xA2CAC9DEF0195E6F;
pub const H_CREATE_NEW_SCRIPTED_CONVERSATION: u64 = 0xD2C91A0B572AAE56;
pub const H_ADD_PED_TO_CONVERSATION: u64 = 0x95D9F4BC443956E7;
pub const H_IS_SCRIPTED_CONVERSATION_CREATED: u64 = 0xD89504D9D7D5057D;
pub const H_IS_SCRIPTED_CONVERSATION_LOADED: u64 = 0xDF0D54BE7A776737;
pub const H_IS_SCRIPTED_CONVERSATION_PLAYING: u64 = 0x1ECC76792F661CF5;
pub const H_GET_CURRENT_SCRIPTED_CONVERSATION_LINE: u64 = 0x480357EE890C295A;
pub const H_SKIP_TO_NEXT_SCRIPTED_CONVERSATION_LINE: u64 = 0x9663FE6B7A61EB00;
pub const H_PAUSE_SCRIPTED_CONVERSATION: u64 = 0x8530AD776CD72B12;
pub const H_RESTART_SCRIPTED_CONVERSATION: u64 = 0x9AEB285D1818C9AC;
pub const H_START_SCRIPT_CONVERSATION: u64 = 0x6B17C62C9635D2DC;
pub const H_PRELOAD_SCRIPT_CONVERSATION: u64 = 0x3B3CAD6166916D87;
pub const H_START_PRELOADED_CONVERSATION: u64 = 0x23641AFE870AF385;
pub const H_STOP_SCRIPTED_CONVERSATION: u64 = 0xD79DEEFB53455EBA;
pub const H_STOP_CURRENT_PLAYING_SPEECH: u64 = 0x79D2F0E66F81D90D;

// --- ANIMSCENE / CUTSCENES ---
pub const H_CREATE_ANIM_SCENE: u64 = 0x1FCA98E33C1437B3;
pub const H_LOAD_ANIM_SCENE: u64 = 0xAF068580194D9DC7;
pub const H_IS_ANIM_SCENE_LOADED: u64 = 0x477122B8D05E7968;
pub const H_START_ANIM_SCENE: u64 = 0xF4D94AF761768700;
pub const H_DELETE_ANIM_SCENE: u64 = 0x84EEDB2C6E650000;
pub const H_DOES_ANIM_SCENE_EXIST: u64 = 0x25557E324489393C;
pub const H_SET_ANIM_SCENE_ORIGIN: u64 = 0x020894BF17A02EF2;
pub const H_SET_ANIM_SCENE_ENTITY: u64 = 0x8B720AD451CA2AB3;
pub const H_IS_ENTITY_PLAYING_ANIM_SCENE: u64 = 0x3AB6C7B0BB0DF4B1;
pub const H_GET_ANIM_SCENE_PHASE: u64 = 0x3FBC3F51BF12DFBF;
pub const H_SET_ANIM_SCENE_PLAY_LIST: u64 = 0x15598CFB25F3DC7E;
pub const H_SET_ANIM_SCENE_RATE: u64 = 0x75820B801CFF262A;
pub const H_GET_ANIM_SCENE_TIME: u64 = 0x61BE7D6186260002;
pub const H_IS_ANIM_SCENE_RUNNING: u64 = 0xCBFC7725DE6CE2E0;
pub const H_IS_ANIM_SCENE_FINISHED: u64 = 0xD8254CB2C586412B;
pub const H_SET_ANIM_SCENE_PAUSED: u64 = 0xD6824B7D24DC0CE0;

// --- CAMERA ---
pub const H_IS_SCREEN_FADED_OUT: u64 = 0xF5472C80DF2FF847;
pub const H_DO_SCREEN_FADE_OUT: u64 = 0x40C719A5E410B9E4;
pub const H_DO_SCREEN_FADE_IN: u64 = 0x6A053CF596F67DF7;
pub const H_GET_GAMEPLAY_CAM_COORD: u64 = 0x595320200B98596E;
pub const H_GET_GAMEPLAY_CAM_ROT: u64 = 0x0252D2B5582957A6;

// --- SCRIPT ---
pub const H_GET_NUMBER_OF_THREADS_RUNNING_SCRIPT: u64 = 0x8E34C953364A76DD;
pub const H_REQUEST_SCRIPT_WITH_NAME_HASH: u64 = 0xF6B9CE3F8D5B9B74;
pub const H_HAS_SCRIPT_WITH_NAME_HASH_LOADED: u64 = 0xA5D8E0C2F3C7EEBC;
pub const H_START_NEW_SCRIPT_WITH_NAME_HASH: u64 = 0xEB1C67C3A5333A92;
pub const H_REQUEST_THREAD_EXIT_FOR_ALL_WITH_NAME: u64 = 0x7423F7835770F619;

// --- CLOCK ---
pub const H_GET_CLOCK_HOURS: u64 = 0xC82CF208C2B19199;
pub const H_GET_CLOCK_MINUTES: u64 = 0x4E162231B823DBBF;
pub const H_GET_CLOCK_SECONDS: u64 = 0xB6101ABE62B5F080;
pub const H_SET_CLOCK_TIME: u64 = 0x3A52C59FFB2DEED8;

// --- MISC / WORLD ---
pub const H_SET_TIME_SCALE: u64 = 0x9682AF6050854856;
pub const H_GET_MISSION_FLAG: u64 = 0xB15CD1CF58771DE1;
pub const H_SET_GAME_PAUSED: u64 = 0xFAEC088D28B1DE4A;
pub const H_SET_WEATHER_TYPE: u64 = 0x59174F1AFE095B5A;
pub const H_GET_PREV_WEATHER_TYPE_HASH_NAME: u64 = 0x4BEB42AEBCA732E9;
pub const H_VAR_STRING: u64 = 0xFA925AC00EB830B9;

// --- GRAPHICS / UIDEBUG / PAD ---
pub const H_DRAW_RECT: u64 = 0x405224591DF02025;
pub const H_BG_SET_TEXT_SCALE: u64 = 0xA1253A3C870B6843;
pub const H_BG_SET_TEXT_COLOR: u64 = 0x16FA5CE47F184F1E;
pub const H_BG_DISPLAY_TEXT: u64 = 0x16794E044C9EFB58;
pub const H_DISABLE_CONTROL_ACTION: u64 = 0xFE99B66D079CF6BC;
pub const H_DISABLE_ALL_CONTROL_ACTIONS: u64 = 0x5F4B6931816E599B;

pub fn player_id() -> i32 {
    invoke_i32(H_PLAYER_ID, &[])
}

pub fn player_ped_id() -> Ped {
    invoke_i32(H_PLAYER_PED_ID, &[])
}

pub fn is_player_free_aiming() -> bool {
    invoke_bool(H_IS_PLAYER_FREE_AIMING, &[arg_i32(player_id())])
}

pub fn get_entity_player_is_free_aiming_at() -> Option<Entity> {
    let mut target: Entity = 0;
    if invoke_bool(
        H_GET_ENTITY_PLAYER_IS_FREE_AIMING_AT,
        &[arg_i32(player_id()), arg_ptr(&mut target)],
    ) && target != 0
    {
        Some(target)
    } else {
        None
    }
}

pub fn get_entity_model(ent: Entity) -> JoaatHash {
    invoke_u32(H_GET_ENTITY_MODEL, &[arg_i32(ent)])
}

pub fn get_entity_coords(ent: Entity) -> Vec3 {
    invoke_vec3(H_GET_ENTITY_COORDS, &[arg_i32(ent), arg_bool(true), arg_bool(false)])
}

pub fn set_entity_coords(ent: Entity, pos: Vec3) {
    invoke_void(
        H_SET_ENTITY_COORDS,
        &[
            arg_i32(ent),
            arg_f32(pos.x),
            arg_f32(pos.y),
            arg_f32(pos.z),
            arg_bool(true),
            arg_bool(false),
            arg_bool(false),
            arg_bool(false),
        ],
    );
}

pub fn get_entity_heading(ent: Entity) -> f32 {
    invoke_f32(H_GET_ENTITY_HEADING, &[arg_i32(ent)])
}

pub fn set_entity_heading(ent: Entity, heading: f32) {
    invoke_void(H_SET_ENTITY_HEADING, &[arg_i32(ent), arg_f32(heading)]);
}

pub fn get_entity_velocity(ent: Entity) -> Vec3 {
    invoke_vec3(H_GET_ENTITY_VELOCITY, &[arg_i32(ent), arg_i32(0)])
}

pub fn set_entity_velocity(ent: Entity, vel: Vec3) {
    invoke_void(
        H_SET_ENTITY_VELOCITY,
        &[arg_i32(ent), arg_f32(vel.x), arg_f32(vel.y), arg_f32(vel.z)],
    );
}

pub fn get_entity_speed(ent: Entity) -> f32 {
    invoke_f32(H_GET_ENTITY_SPEED, &[arg_i32(ent)])
}

pub fn does_entity_exist(ent: Entity) -> bool {
    ent != 0 && invoke_bool(H_DOES_ENTITY_EXIST, &[arg_i32(ent)])
}

pub fn is_entity_dead(ent: Entity) -> bool {
    ent != 0 && invoke_bool(H_IS_ENTITY_DEAD, &[arg_i32(ent)])
}

pub fn is_entity_mission_entity(ent: Entity) -> bool {
    ent != 0 && invoke_bool(H_IS_ENTITY_A_MISSION_ENTITY, &[arg_i32(ent)])
}

pub fn delete_entity(mut ent: Entity) {
    if ent != 0 {
        invoke_void(H_DELETE_ENTITY, &[arg_ptr(&mut ent)]);
    }
}

pub fn get_entity_health(ent: Entity) -> i32 {
    invoke_i32(H_GET_ENTITY_HEALTH, &[arg_i32(ent)])
}

pub fn get_entity_max_health(ent: Entity) -> i32 {
    invoke_i32(H_GET_ENTITY_MAX_HEALTH, &[arg_i32(ent), arg_bool(false)])
}

pub fn set_entity_health(ent: Entity, health: i32) {
    invoke_void(H_SET_ENTITY_HEALTH, &[arg_i32(ent), arg_i32(health), arg_i32(0)]);
}

pub fn set_entity_invincible(ent: Entity, invincible: bool) {
    invoke_void(H_SET_ENTITY_INVINCIBLE, &[arg_i32(ent), arg_bool(invincible)]);
}

pub fn set_entity_visible(ent: Entity, visible: bool) {
    invoke_void(H_SET_ENTITY_VISIBLE, &[arg_i32(ent), arg_bool(visible)]);
}

pub fn freeze_entity_position(ent: Entity, frozen: bool) {
    invoke_void(H_FREEZE_ENTITY_POSITION, &[arg_i32(ent), arg_bool(frozen)]);
}

pub fn request_model(model: JoaatHash) {
    invoke_void(H_REQUEST_MODEL, &[arg_u32(model), arg_bool(false)]);
}

pub fn has_model_loaded(model: JoaatHash) -> bool {
    invoke_bool(H_HAS_MODEL_LOADED, &[arg_u32(model)])
}

/// Spawns a ped and immediately applies `_SET_RANDOM_OUTFIT_VARIATION` so RDR2 renders it visibly!
pub fn create_ped_visible(model: JoaatHash, pos: Vec3, heading: f32) -> Ped {
    let ped = invoke_i32(
        H_CREATE_PED,
        &[
            arg_u32(model),
            arg_f32(pos.x),
            arg_f32(pos.y),
            arg_f32(pos.z),
            arg_f32(heading),
            arg_bool(false),
            arg_bool(false),
            arg_bool(false),
            arg_bool(false),
        ],
    );
    if ped != 0 {
        invoke_void(H_SET_RANDOM_OUTFIT_VARIATION, &[arg_i32(ped), arg_bool(true)]);
        invoke_void(H_SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[arg_i32(ped), arg_bool(true)]);
    }
    ped
}

pub fn create_vehicle(model: JoaatHash, pos: Vec3, heading: f32) -> Vehicle {
    invoke_i32(
        H_CREATE_VEHICLE,
        &[
            arg_u32(model),
            arg_f32(pos.x),
            arg_f32(pos.y),
            arg_f32(pos.z),
            arg_f32(heading),
            arg_bool(false),
            arg_bool(false),
            arg_bool(false),
            arg_bool(false),
        ],
    )
}

pub fn is_ped_human(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_HUMAN, &[arg_i32(ped)])
}

pub fn is_ped_on_mount(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_ON_MOUNT, &[arg_i32(ped)])
}

pub fn get_mount(ped: Ped) -> Entity {
    invoke_i32(H_GET_MOUNT, &[arg_i32(ped)])
}

pub fn set_ped_onto_mount(ped: Ped, mount: Entity, seat: i32) {
    invoke_void(
        H_SET_PED_ONTO_MOUNT,
        &[arg_i32(ped), arg_i32(mount), arg_i32(seat), arg_bool(true)],
    );
}

pub fn is_ped_in_any_vehicle(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_IN_ANY_VEHICLE, &[arg_i32(ped), arg_bool(false)])
}

pub fn get_vehicle_ped_is_in(ped: Ped) -> Vehicle {
    invoke_i32(H_GET_VEHICLE_PED_IS_IN, &[arg_i32(ped), arg_bool(false)])
}

pub fn set_ped_into_vehicle(ped: Ped, veh: Vehicle, seat: i32) {
    invoke_void(H_SET_PED_INTO_VEHICLE, &[arg_i32(ped), arg_i32(veh), arg_i32(seat)]);
}

pub fn is_ped_shooting(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_SHOOTING, &[arg_i32(ped)])
}

pub fn is_ped_ragdoll(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_RAGDOLL, &[arg_i32(ped)])
}

pub fn is_ped_in_combat(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_IN_COMBAT, &[arg_i32(ped), arg_i32(0)])
}

pub fn is_ped_walking(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_WALKING, &[arg_i32(ped)])
}

pub fn is_ped_running(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_RUNNING, &[arg_i32(ped)])
}

pub fn is_ped_sprinting(ped: Ped) -> bool {
    invoke_bool(H_IS_PED_SPRINTING, &[arg_i32(ped)])
}

pub fn apply_damage_to_ped(ped: Ped, damage: i32, bone_id: i32, killer: Ped) {
    invoke_void(
        H_APPLY_DAMAGE_TO_PED,
        &[arg_i32(ped), arg_i32(damage.max(1)), arg_bool(false), arg_i32(bone_id), arg_i32(killer)],
    );
}

pub fn set_ped_to_ragdoll(ped: Ped, duration_ms: i32) {
    invoke_void(H_SET_PED_CAN_RAGDOLL, &[arg_i32(ped), arg_bool(true)]);
    let _ = invoke_bool(
        H_SET_PED_TO_RAGDOLL,
        &[
            arg_i32(ped),
            arg_i32(duration_ms),
            arg_i32(duration_ms),
            arg_i32(0),
            arg_bool(false),
            arg_bool(false),
            0,
        ],
    );
}

pub fn task_go_to_coord(ped: Ped, pos: Vec3, speed: f32) {
    invoke_void(
        H_TASK_GO_TO_COORD_ANY_MEANS,
        &[
            arg_i32(ped),
            arg_f32(pos.x),
            arg_f32(pos.y),
            arg_f32(pos.z),
            arg_f32(speed.clamp(0.5, 3.0)),
            arg_i32(0),
            arg_bool(false),
            arg_i32(0),
            arg_f32(-1.0),
        ],
    );
}

pub fn task_aim_gun_at_coord(ped: Ped, target: Vec3, duration_ms: i32) {
    invoke_void(
        H_TASK_AIM_GUN_AT_COORD,
        &[
            arg_i32(ped),
            arg_f32(target.x),
            arg_f32(target.y),
            arg_f32(target.z),
            arg_i32(duration_ms),
            arg_bool(false),
            arg_bool(false),
        ],
    );
}

pub fn task_shoot_at_coord(ped: Ped, target: Vec3, duration_ms: i32) {
    invoke_void(
        H_TASK_SHOOT_AT_COORD,
        &[
            arg_i32(ped),
            arg_f32(target.x),
            arg_f32(target.y),
            arg_f32(target.z),
            arg_i32(duration_ms),
            arg_u32(redcoop_protocol::joaat("FIRING_PATTERN_FULL_AUTO")),
            arg_i32(0),
        ],
    );
}

pub fn clear_ped_tasks(ped: Ped) {
    invoke_void(H_CLEAR_PED_TASKS, &[arg_i32(ped), arg_bool(true), arg_bool(true)]);
}

pub fn get_current_ped_weapon(ped: Ped) -> JoaatHash {
    let mut weapon: u32 = 0;
    let _ = invoke_bool(
        H_GET_CURRENT_PED_WEAPON,
        &[arg_i32(ped), arg_ptr(&mut weapon), arg_bool(true), arg_i32(0), arg_bool(false)],
    );
    weapon
}

pub fn give_delayed_weapon(ped: Ped, weapon: JoaatHash, ammo: i32) {
    invoke_void(
        H_GIVE_DELAYED_WEAPON_TO_PED,
        &[arg_i32(ped), arg_u32(weapon), arg_i32(ammo), arg_bool(true), arg_u32(0)],
    );
}

pub fn set_current_ped_weapon(ped: Ped, weapon: JoaatHash) {
    invoke_void(
        H_SET_CURRENT_PED_WEAPON,
        &[arg_i32(ped), arg_u32(weapon), arg_bool(true), arg_i32(0), arg_bool(false), arg_bool(false)],
    );
}

pub fn blip_add_for_coords(style: JoaatHash, pos: Vec3) -> Blip {
    invoke_i32(
        H_BLIP_ADD_FOR_COORDS,
        &[arg_u32(style), arg_f32(pos.x), arg_f32(pos.y), arg_f32(pos.z)],
    )
}

pub fn blip_add_for_entity(style: JoaatHash, ent: Entity) -> Blip {
    invoke_i32(H_BLIP_ADD_FOR_ENTITY, &[arg_u32(style), arg_i32(ent)])
}

pub fn get_blip_from_entity(ent: Entity) -> Blip {
    invoke_i32(H_GET_BLIP_FROM_ENTITY, &[arg_i32(ent)])
}

pub fn does_blip_exist(blip: Blip) -> bool {
    blip != 0 && invoke_bool(H_DOES_BLIP_EXIST, &[arg_i32(blip)])
}

pub fn get_blip_coords(blip: Blip) -> Vec3 {
    invoke_vec3(H_GET_BLIP_COORDS, &[arg_i32(blip)])
}

pub fn set_blip_sprite(blip: Blip, sprite: JoaatHash) {
    invoke_void(H_SET_BLIP_SPRITE, &[arg_i32(blip), arg_u32(sprite), arg_bool(true)]);
}

pub fn set_blip_name(blip: Blip, name: &str) {
    if blip == 0 || name.is_empty() {
        return;
    }
    let Ok(c_text) = CString::new(name) else { return };
    let literal = c"LITERAL_STRING";
    let var_ptr = match invoke_raw(
        H_VAR_STRING,
        &[arg_i32(10), arg_ptr(literal.as_ptr()), arg_ptr(c_text.as_ptr())],
    ) {
        Some(ptr) if !ptr.is_null() => unsafe { *ptr },
        _ => return,
    };
    if var_ptr != 0 {
        invoke_void(H_SET_BLIP_NAME, &[arg_i32(blip), var_ptr]);
    }
}

pub fn remove_blip(mut blip: Blip) {
    if blip != 0 {
        invoke_void(H_REMOVE_BLIP, &[arg_ptr(&mut blip)]);
    }
}

pub fn is_waypoint_active() -> bool {
    invoke_bool(H_IS_WAYPOINT_ACTIVE, &[])
}

pub fn get_waypoint_coords() -> Vec3 {
    invoke_vec3(H_GET_WAYPOINT_COORDS, &[])
}

pub fn set_gps_route(color_hash: JoaatHash, waypoints: &[Vec3]) {
    invoke_void(H_CLEAR_GPS_MULTI_ROUTE, &[]);
    if waypoints.is_empty() {
        invoke_void(H_SET_GPS_MULTI_ROUTE_RENDER, &[arg_bool(false)]);
        return;
    }
    invoke_void(
        H_START_GPS_MULTI_ROUTE,
        &[arg_u32(color_hash), arg_bool(true), arg_bool(true)],
    );
    for pt in waypoints {
        invoke_void(
            H_ADD_POINT_TO_GPS_MULTI_ROUTE,
            &[arg_f32(pt.x), arg_f32(pt.y), arg_f32(pt.z), arg_bool(false)],
        );
    }
    invoke_void(H_SET_GPS_MULTI_ROUTE_RENDER, &[arg_bool(true)]);
}

/// RDR2 ambient speech parameter struct passed to `PLAY_PED_AMBIENT_SPEECH_NATIVE`.
#[repr(C)]
struct SpeechParams {
    speech_name: *const i8,
    voice_name: *const i8,
    variation: i32,
    speech_param_hash: u32,
    listener_ped: i32,
    sync_over_net: i32,
    speech_line: i32,
}

pub fn play_ped_ambient_speech(ped: Ped, speech_name: &str, voice_name: &str, speech_param: &str, line: i32) -> bool {
    let Ok(c_speech) = CString::new(speech_name) else { return false };
    let Ok(c_voice) = CString::new(voice_name) else { return false };
    let params = SpeechParams {
        speech_name: c_speech.as_ptr(),
        voice_name: c_voice.as_ptr(),
        variation: 1,
        speech_param_hash: redcoop_protocol::joaat(speech_param),
        listener_ped: 0,
        sync_over_net: 0,
        speech_line: line,
    };
    invoke_bool(H_PLAY_PED_AMBIENT_SPEECH_NATIVE, &[arg_i32(ped), arg_ptr(&params)])
}

pub fn is_any_speech_playing(ped: Ped) -> bool {
    invoke_bool(H_IS_ANY_SPEECH_PLAYING, &[arg_i32(ped)])
}

pub fn is_any_conversation_playing() -> bool {
    invoke_bool(H_IS_ANY_CONVERSATION_PLAYING, &[arg_bool(false)])
}

pub fn create_new_scripted_conversation(convo_root: &str) -> bool {
    let Ok(c) = CString::new(convo_root) else { return false };
    invoke_bool(H_CREATE_NEW_SCRIPTED_CONVERSATION, &[arg_ptr(c.as_ptr())])
}

pub fn add_ped_to_conversation(convo_root: &str, ped: Ped, character_name: &str) {
    let (Ok(c_root), Ok(c_char)) = (CString::new(convo_root), CString::new(character_name)) else {
        return;
    };
    invoke_void(
        H_ADD_PED_TO_CONVERSATION,
        &[arg_ptr(c_root.as_ptr()), arg_i32(ped), arg_ptr(c_char.as_ptr())],
    );
}

pub fn is_scripted_conversation_created(convo_root: &str) -> bool {
    let Ok(c) = CString::new(convo_root) else { return false };
    invoke_bool(H_IS_SCRIPTED_CONVERSATION_CREATED, &[arg_ptr(c.as_ptr())])
}

pub fn is_scripted_conversation_loaded(convo_root: &str) -> bool {
    let Ok(c) = CString::new(convo_root) else { return false };
    invoke_bool(H_IS_SCRIPTED_CONVERSATION_LOADED, &[arg_ptr(c.as_ptr())])
}

pub fn is_scripted_conversation_playing(convo_root: &str) -> bool {
    let Ok(c) = CString::new(convo_root) else { return false };
    invoke_bool(H_IS_SCRIPTED_CONVERSATION_PLAYING, &[arg_ptr(c.as_ptr())])
}

pub fn get_current_scripted_conversation_line(convo_root: &str) -> i32 {
    if convo_root.is_empty() {
        return -1;
    }
    let Ok(c) = CString::new(convo_root) else { return -1 };
    invoke_i32(H_GET_CURRENT_SCRIPTED_CONVERSATION_LINE, &[arg_ptr(c.as_ptr())])
}

pub fn skip_to_next_scripted_conversation_line(convo_root: &str) {
    if let Ok(c) = CString::new(convo_root) {
        invoke_void(H_SKIP_TO_NEXT_SCRIPTED_CONVERSATION_LINE, &[arg_ptr(c.as_ptr())]);
    }
}

pub fn pause_scripted_conversation(convo_root: &str, pause: bool) {
    if convo_root.is_empty() {
        return;
    }
    let Ok(c) = CString::new(convo_root) else { return };
    if pause {
        invoke_void(
            H_PAUSE_SCRIPTED_CONVERSATION,
            &[arg_ptr(c.as_ptr()), arg_bool(true), arg_bool(false), arg_bool(false), arg_bool(false)],
        );
    } else {
        invoke_void(H_RESTART_SCRIPTED_CONVERSATION, &[arg_ptr(c.as_ptr())]);
    }
}

pub fn start_script_conversation(root_name: &str) {
    if let Ok(c) = CString::new(root_name) {
        invoke_void(
            H_START_SCRIPT_CONVERSATION,
            &[arg_ptr(c.as_ptr()), arg_bool(true), arg_bool(true), arg_bool(false)],
        );
    }
}

pub fn preload_script_conversation(root_name: &str) {
    if let Ok(c) = CString::new(root_name) {
        invoke_void(
            H_PRELOAD_SCRIPT_CONVERSATION,
            &[arg_ptr(c.as_ptr()), arg_bool(true), arg_bool(true), arg_bool(false)],
        );
    }
}

pub fn start_preloaded_conversation(root_name: &str) {
    if let Ok(c) = CString::new(root_name) {
        invoke_void(H_START_PRELOADED_CONVERSATION, &[arg_ptr(c.as_ptr())]);
    }
}

pub fn stop_scripted_conversation(root_name: &str) {
    if let Ok(c) = CString::new(root_name) {
        let _ = invoke_i32(
            H_STOP_SCRIPTED_CONVERSATION,
            &[arg_ptr(c.as_ptr()), arg_bool(true), arg_bool(true)],
        );
    }
}

pub fn stop_current_playing_speech(ped: Ped) {
    invoke_void(H_STOP_CURRENT_PLAYING_SPEECH, &[arg_i32(ped), arg_i32(0)]);
}

pub fn create_anim_scene(anim_dict: &str, playback_list: &str) -> AnimScene {
    let (Ok(c_dict), Ok(c_list)) = (CString::new(anim_dict), CString::new(playback_list)) else {
        return 0;
    };
    invoke_i32(
        H_CREATE_ANIM_SCENE,
        &[arg_ptr(c_dict.as_ptr()), arg_i32(0), arg_ptr(c_list.as_ptr()), arg_bool(false), arg_bool(true)],
    )
}

pub fn load_anim_scene(scene: AnimScene) {
    invoke_void(H_LOAD_ANIM_SCENE, &[arg_i32(scene)]);
}

pub fn is_anim_scene_loaded(scene: AnimScene) -> bool {
    invoke_bool(H_IS_ANIM_SCENE_LOADED, &[arg_i32(scene), arg_bool(true), arg_bool(false)])
}

pub fn start_anim_scene(scene: AnimScene) {
    invoke_void(H_START_ANIM_SCENE, &[arg_i32(scene)]);
}

pub fn delete_anim_scene(scene: AnimScene) {
    if scene != 0 {
        invoke_void(H_DELETE_ANIM_SCENE, &[arg_i32(scene)]);
    }
}

pub fn does_anim_scene_exist(scene: AnimScene) -> bool {
    scene != 0 && invoke_bool(H_DOES_ANIM_SCENE_EXIST, &[arg_i32(scene)])
}

pub fn set_anim_scene_origin(scene: AnimScene, pos: Vec3, heading: f32) {
    invoke_void(
        H_SET_ANIM_SCENE_ORIGIN,
        &[
            arg_i32(scene),
            arg_f32(pos.x),
            arg_f32(pos.y),
            arg_f32(pos.z),
            arg_f32(0.0),
            arg_f32(0.0),
            arg_f32(heading),
            arg_i32(2),
        ],
    );
}

pub fn set_anim_scene_entity(scene: AnimScene, entity_name: &str, entity: Entity) {
    if let Ok(c_name) = CString::new(entity_name) {
        invoke_void(
            H_SET_ANIM_SCENE_ENTITY,
            &[arg_i32(scene), arg_ptr(c_name.as_ptr()), arg_i32(entity), arg_i32(0)],
        );
    }
}

pub fn get_anim_scene_phase(scene: AnimScene) -> f32 {
    invoke_f32(H_GET_ANIM_SCENE_PHASE, &[arg_i32(scene)])
}

pub fn get_anim_scene_time(scene: AnimScene) -> f32 {
    invoke_f32(H_GET_ANIM_SCENE_TIME, &[arg_i32(scene)])
}

pub fn set_anim_scene_rate(scene: AnimScene, rate: f32) {
    invoke_void(H_SET_ANIM_SCENE_RATE, &[arg_i32(scene), arg_f32(rate)]);
}

pub fn set_anim_scene_paused(scene: AnimScene, paused: bool) {
    invoke_void(H_SET_ANIM_SCENE_PAUSED, &[arg_i32(scene), arg_bool(paused)]);
}

pub fn set_anim_scene_play_list(scene: AnimScene, list: &str, active: bool) {
    if let Ok(c) = CString::new(list) {
        invoke_void(
            H_SET_ANIM_SCENE_PLAY_LIST,
            &[arg_i32(scene), arg_ptr(c.as_ptr()), arg_bool(active)],
        );
    }
}

pub fn is_anim_scene_running(scene: AnimScene) -> bool {
    invoke_bool(H_IS_ANIM_SCENE_RUNNING, &[arg_i32(scene), arg_bool(false)])
}

pub fn is_anim_scene_finished(scene: AnimScene) -> bool {
    invoke_bool(H_IS_ANIM_SCENE_FINISHED, &[arg_i32(scene), arg_bool(false)])
}

pub fn is_screen_faded_out() -> bool {
    invoke_bool(H_IS_SCREEN_FADED_OUT, &[])
}

pub fn do_screen_fade_out(ms: i32) {
    invoke_void(H_DO_SCREEN_FADE_OUT, &[arg_i32(ms)]);
}

pub fn do_screen_fade_in(ms: i32) {
    invoke_void(H_DO_SCREEN_FADE_IN, &[arg_i32(ms)]);
}

pub fn get_gameplay_cam_coord() -> Vec3 {
    invoke_vec3(H_GET_GAMEPLAY_CAM_COORD, &[])
}

pub fn get_gameplay_cam_rot() -> Vec3 {
    invoke_vec3(H_GET_GAMEPLAY_CAM_ROT, &[arg_i32(2)])
}

pub fn get_running_script_threads(script_hash: JoaatHash) -> i32 {
    invoke_i32(H_GET_NUMBER_OF_THREADS_RUNNING_SCRIPT, &[arg_u32(script_hash)])
}

pub fn request_thread_exit_for_all(script_hash: JoaatHash) {
    invoke_void(H_REQUEST_THREAD_EXIT_FOR_ALL_WITH_NAME, &[arg_u32(script_hash)]);
}

pub fn get_clock_hms() -> (u8, u8, u8) {
    let h = invoke_i32(H_GET_CLOCK_HOURS, &[]).clamp(0, 23) as u8;
    let m = invoke_i32(H_GET_CLOCK_MINUTES, &[]).clamp(0, 59) as u8;
    let s = invoke_i32(H_GET_CLOCK_SECONDS, &[]).clamp(0, 59) as u8;
    (h, m, s)
}

pub fn set_clock_time(hour: u8, minute: u8, second: u8) {
    invoke_void(
        H_SET_CLOCK_TIME,
        &[arg_i32(hour as i32), arg_i32(minute as i32), arg_i32(second as i32)],
    );
}

pub fn set_time_scale(scale: f32) {
    invoke_void(H_SET_TIME_SCALE, &[arg_f32(scale.clamp(0.1, 2.0))]);
}

pub fn get_mission_flag() -> bool {
    invoke_bool(H_GET_MISSION_FLAG, &[])
}

pub fn set_game_paused(paused: bool) {
    invoke_void(H_SET_GAME_PAUSED, &[arg_bool(paused)]);
}

pub fn get_prev_weather_type() -> JoaatHash {
    invoke_u32(H_GET_PREV_WEATHER_TYPE_HASH_NAME, &[])
}

pub fn set_weather_type(weather_hash: JoaatHash, transition: bool, transition_time: f32) {
    invoke_void(
        H_SET_WEATHER_TYPE,
        &[
            arg_u32(weather_hash),
            arg_bool(true),
            arg_bool(true),
            arg_bool(transition),
            arg_f32(transition_time),
            arg_bool(false),
        ],
    );
}

pub fn draw_rect(x: f32, y: f32, width: f32, height: f32, r: i32, g: i32, b: i32, a: i32) {
    invoke_void(
        H_DRAW_RECT,
        &[
            arg_f32(x),
            arg_f32(y),
            arg_f32(width),
            arg_f32(height),
            arg_i32(r),
            arg_i32(g),
            arg_i32(b),
            arg_i32(a),
            arg_bool(false),
            arg_bool(true),
        ],
    );
}

pub fn draw_text(text: &str, x: f32, y: f32, scale: f32, r: i32, g: i32, b: i32, a: i32, centered: bool) {
    let Ok(c_text) = CString::new(text) else { return };
    let literal = c"LITERAL_STRING";
    let var_ptr = match invoke_raw(
        H_VAR_STRING,
        &[arg_i32(10), arg_ptr(literal.as_ptr()), arg_ptr(c_text.as_ptr())],
    ) {
        Some(ptr) if !ptr.is_null() => unsafe { *ptr },
        _ => return,
    };
    if var_ptr == 0 {
        return;
    }
    let draw_x = if centered {
        let est_half_w = (text.len() as f32) * scale * 0.0085;
        (x - est_half_w).clamp(0.01, 0.95)
    } else {
        x
    };
    invoke_void(H_BG_SET_TEXT_SCALE, &[arg_f32(scale), arg_f32(scale)]);
    invoke_void(
        H_BG_SET_TEXT_COLOR,
        &[arg_i32(r), arg_i32(g), arg_i32(b), arg_i32(a)],
    );
    invoke_void(H_BG_DISPLAY_TEXT, &[var_ptr, arg_f32(draw_x), arg_f32(y)]);
}

pub fn disable_control_action(input_group: i32, control: u32) {
    invoke_void(
        H_DISABLE_CONTROL_ACTION,
        &[arg_i32(input_group), arg_u32(control), arg_bool(true)],
    );
}

pub fn disable_all_control_actions(input_group: i32) {
    invoke_void(H_DISABLE_ALL_CONTROL_ACTIONS, &[arg_i32(input_group)]);
}
