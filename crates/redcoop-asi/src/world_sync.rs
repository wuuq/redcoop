//! Host-Owned World Scanner & Guest Mirror-World Replicator.
//! Implements the proven single-authority RDR2 co-op model:
//! - Host owns all story mission NPCs, gang companions, enemies, horses, and wagons.
//! - Guests render smoothly interpolated mirror entities with real locomotion tasks,
//!   weapons, ragdolls, and radar blips, and relay gunfire damage back to Host.

use crate::natives::{self, Blip, Entity, Ped};
use crate::scripthook;
use redcoop_protocol::*;
use redcoop_sync::{EntityInterpolator, TransformSample};
use std::collections::{HashMap, HashSet};

const MAX_SYNC_RADIUS_M: f32 = 135.0;
const MAX_ENTITIES_PER_BATCH: usize = 48;

/// Host-side world pool scanner & entity net_id registry.
#[derive(Default)]
pub struct HostWorldScanner {
    next_net_id: u64,
    handle_to_net: HashMap<Entity, u64>,
    net_to_handle: HashMap<u64, Entity>,
    active_net_ids: HashSet<u64>,
}

impl HostWorldScanner {
    pub fn new() -> Self {
        Self {
            next_net_id: 1000,
            handle_to_net: HashMap::new(),
            net_to_handle: HashMap::new(),
            active_net_ids: HashSet::new(),
        }
    }

    pub fn clear(&mut self) {
        self.handle_to_net.clear();
        self.net_to_handle.clear();
        self.active_net_ids.clear();
    }

    /// Scan all nearby Host peds and vehicles/wagons, returning:
    /// - `(entities, removed_net_ids)` for `WorldEntityBatch`
    /// - `mission_markers` extracted from entity radar blips (companions, enemies, targets, wagons)
    pub fn scan(
        &mut self,
        host_ped: Ped,
        host_pos: Vec3,
        excluded_handles: &HashSet<Entity>,
        master_us: MasterClockUs,
    ) -> (Vec<WorldEntityState>, Vec<u64>, Vec<MapMarker>) {
        let max_dist_sq = MAX_SYNC_RADIUS_M * MAX_SYNC_RADIUS_M;
        let host_mount = if natives::is_ped_on_mount(host_ped) {
            natives::get_mount(host_ped)
        } else {
            0
        };

        let mut scored: Vec<(i32, Entity, bool)> = Vec::new();

        // 1. Collect nearby peds (NPCs, companions, enemies, horses)
        for ped in scripthook::world_get_all_peds(256) {
            if ped == 0
                || ped == host_ped
                || ped == host_mount
                || excluded_handles.contains(&ped)
                || !natives::does_entity_exist(ped)
            {
                continue;
            }
            let pos = natives::get_entity_coords(ped);
            let dist_sq = host_pos.distance_sq(pos);
            if dist_sq > max_dist_sq {
                continue;
            }
            let is_mission = natives::is_entity_mission_entity(ped);
            let has_blip = natives::does_blip_exist(natives::get_blip_from_entity(ped));
            let in_combat = natives::is_ped_in_combat(ped);
            let mut priority = -(dist_sq.sqrt() as i32);
            if is_mission {
                priority += 500;
            }
            if has_blip {
                priority += 400;
            }
            if in_combat {
                priority += 300;
            }
            scored.push((priority, ped, false));
        }

        // 2. Collect nearby vehicles/wagons
        for veh in scripthook::world_get_all_vehicles(128) {
            if veh == 0 || excluded_handles.contains(&veh) || !natives::does_entity_exist(veh) {
                continue;
            }
            let pos = natives::get_entity_coords(veh);
            let dist_sq = host_pos.distance_sq(pos);
            if dist_sq > max_dist_sq {
                continue;
            }
            let is_mission = natives::is_entity_mission_entity(veh);
            let mut priority = -(dist_sq.sqrt() as i32) + 120;
            if is_mission {
                priority += 550;
            }
            scored.push((priority, veh, true));
        }

        // Sort highest priority first (mission NPCs, blipped entities, combat enemies, nearest)
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored.truncate(MAX_ENTITIES_PER_BATCH);

        let mut next_active = HashSet::with_capacity(scored.len());
        let mut entities = Vec::with_capacity(scored.len());
        let mut markers = Vec::new();

        for (_, handle, is_veh) in scored {
            let net_id = self.get_or_assign_id(handle);
            next_active.insert(net_id);

            let model_hash = natives::get_entity_model(handle);
            let pos = natives::get_entity_coords(handle);
            let vel = natives::get_entity_velocity(handle);
            let heading = natives::get_entity_heading(handle);
            let health = natives::get_entity_health(handle);
            let dead = natives::is_entity_dead(handle);
            let is_mission = natives::is_entity_mission_entity(handle);
            let weapon_hash = if !is_veh {
                natives::get_current_ped_weapon(handle)
            } else {
                0
            };
            let is_human = !is_veh && natives::is_ped_human(handle);
            let is_companion = is_mission && is_human && !natives::is_ped_in_combat(handle);

            // Mirror any entity blip from Host's radar onto Guest's map!
            let ent_blip = natives::get_blip_from_entity(handle);
            if natives::does_blip_exist(ent_blip) {
                let bpos = natives::get_blip_coords(ent_blip);
                let kind = if is_companion {
                    MarkerKind::Companion
                } else if natives::is_ped_in_combat(handle) {
                    MarkerKind::ObjectiveTarget
                } else {
                    MarkerKind::MainStoryMission
                };
                let (style, sprite, label) = match kind {
                    MarkerKind::Companion => (
                        joaat("BLIP_STYLE_FRIENDLY"),
                        joaat("BLIP_AMBIENT_COMPANION"),
                        "Companion",
                    ),
                    MarkerKind::ObjectiveTarget => (
                        joaat("BLIP_STYLE_ENEMY"),
                        joaat("BLIP_AMBIENT_BOUNTY_TARGET"),
                        "Mission Target",
                    ),
                    _ => (
                        joaat("BLIP_STYLE_WAYPOINT"),
                        joaat("BLIP_MISSION"),
                        "Mission Objective",
                    ),
                };
                markers.push(MapMarker {
                    id: 100_000 + net_id,
                    kind,
                    sprite_hash: sprite,
                    modifier_hash: 0,
                    blip_style_hash: style,
                    pos: if bpos.distance_sq(Vec3::ZERO) > 1.0 { bpos } else { pos },
                    radius: 0.0,
                    label: label.into(),
                    owner_peer: None,
                    flash: false,
                    route_enabled: false,
                });
            }

            let role_tag = if is_veh {
                "vehicle".into()
            } else if is_companion {
                "companion".into()
            } else if !is_human {
                "mount".into()
            } else {
                String::new()
            };

            entities.push(WorldEntityState {
                net_id,
                model_hash,
                role_tag,
                is_companion,
                is_vehicle_or_mount: is_veh || !is_human,
                pos,
                vel,
                heading,
                health,
                dead,
                weapon_hash,
                anim_dict_hash: 0,
                anim_name_hash: 0,
                anim_phase: 0.0,
                master_time_us: master_us,
            });
        }

        let mut removed = Vec::new();
        for &old_id in &self.active_net_ids {
            if !next_active.contains(&old_id) {
                removed.push(old_id);
                if let Some(h) = self.net_to_handle.remove(&old_id) {
                    self.handle_to_net.remove(&h);
                }
            }
        }
        self.active_net_ids = next_active;

        (entities, removed, markers)
    }

    /// Apply synchronized gunfire/melee damage from a Guest onto the real Host mission NPC!
    pub fn apply_guest_combat_hit(&self, hit: &CombatHitEvent, host_ped: Ped) -> bool {
        let Some(&handle) = self.net_to_handle.get(&hit.target_net_id) else {
            return false;
        };
        if !natives::does_entity_exist(handle) || natives::is_entity_dead(handle) {
            return false;
        }
        if hit.lethal {
            natives::set_entity_health(handle, 0);
        } else {
            natives::apply_damage_to_ped(handle, hit.damage.clamp(1, 500), hit.bone_id, host_ped);
        }
        true
    }

    fn get_or_assign_id(&mut self, handle: Entity) -> u64 {
        if let Some(&id) = self.handle_to_net.get(&handle) {
            return id;
        }
        let id = self.next_net_id;
        self.next_net_id += 1;
        self.handle_to_net.insert(handle, id);
        self.net_to_handle.insert(id, handle);
        id
    }
}

struct MirrorEntity {
    net_id: u64,
    handle: Entity,
    blip: Blip,
    model_hash: JoaatHash,
    is_vehicle: bool,
    is_companion: bool,
    interp: EntityInterpolator,
    last_weapon: JoaatHash,
    last_synced_health: i32,
    dead: bool,
    last_task_us: i64,
}

/// Guest-side mirror world: spawns, interpolates, animates, and detects hits on Host entities.
#[derive(Default)]
pub struct GuestMirrorWorld {
    entities: HashMap<u64, MirrorEntity>,
}

impl GuestMirrorWorld {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mirror_handles(&self) -> Vec<(u64, Entity, bool, JoaatHash)> {
        self.entities
            .values()
            .filter(|e| e.handle != 0)
            .map(|e| (e.net_id, e.handle, e.is_companion, e.model_hash))
            .collect()
    }

    pub fn on_batch(&mut self, batch: Vec<WorldEntityState>, removed: Vec<u64>) {
        for rid in removed {
            if let Some(m) = self.entities.remove(&rid) {
                natives::delete_entity(m.handle);
                natives::remove_blip(m.blip);
            }
        }

        for st in batch {
            let is_vehicle = st.role_tag == "vehicle";
            let entry = self.entities.entry(st.net_id).or_insert_with(|| MirrorEntity {
                net_id: st.net_id,
                handle: 0,
                blip: 0,
                model_hash: st.model_hash,
                is_vehicle,
                is_companion: st.is_companion,
                interp: EntityInterpolator::default(),
                last_weapon: 0,
                last_synced_health: st.health.max(100),
                dead: st.dead,
                last_task_us: 0,
            });

            entry.is_companion = st.is_companion;
            entry.dead = st.dead;
            entry.interp.push_sample(TransformSample {
                master_time_us: st.master_time_us,
                pos: st.pos,
                vel: st.vel,
                heading: st.heading,
            });

            if natives::does_entity_exist(entry.handle) {
                if st.dead && !natives::is_entity_dead(entry.handle) {
                    natives::set_entity_health(entry.handle, 0);
                    if !entry.is_vehicle {
                        natives::set_ped_to_ragdoll(entry.handle, 2500);
                    }
                } else if !st.dead && st.health > 0 {
                    entry.last_synced_health = st.health;
                }

                if !entry.is_vehicle && st.weapon_hash != 0 && st.weapon_hash != entry.last_weapon {
                    entry.last_weapon = st.weapon_hash;
                    natives::give_delayed_weapon(entry.handle, st.weapon_hash, 120);
                    natives::set_current_ped_weapon(entry.handle, st.weapon_hash);
                }
            }
        }
    }

    /// Update all mirror entities every frame and collect any combat hits landed by the local Guest.
    pub fn tick_and_collect_hits(
        &mut self,
        master_us: MasterClockUs,
        local_us: i64,
        guest_peer_id: PeerId,
        guest_ped: Ped,
    ) -> Vec<CombatHitEvent> {
        let mut hits = Vec::new();
        let guest_shooting = natives::is_ped_shooting(guest_ped);
        let aimed_ent = natives::get_entity_player_is_free_aiming_at();
        let guest_weapon = natives::get_current_ped_weapon(guest_ped);

        for m in self.entities.values_mut() {
            let Some(tf) = m.interp.sample_at(master_us) else {
                continue;
            };

            if !natives::does_entity_exist(m.handle) && m.model_hash != 0 {
                natives::request_model(m.model_hash);
                if natives::has_model_loaded(m.model_hash) {
                    let h = if m.is_vehicle {
                        natives::create_vehicle(m.model_hash, tf.pos, tf.heading)
                    } else {
                        natives::create_ped_visible(m.model_hash, tf.pos, tf.heading)
                    };
                    if h != 0 {
                        // Companions stay invincible to stray friendly fire; enemies can take damage for hit detection
                        natives::set_entity_invincible(h, m.is_companion);
                        m.handle = h;
                        m.last_synced_health = natives::get_entity_health(h).max(100);
                        if m.is_companion {
                            let b = natives::blip_add_for_entity(joaat("BLIP_STYLE_FRIENDLY"), h);
                            if b != 0 {
                                natives::set_blip_sprite(b, joaat("BLIP_AMBIENT_COMPANION"));
                                m.blip = b;
                            }
                        }
                    }
                }
                continue;
            }

            if !natives::does_entity_exist(m.handle) {
                continue;
            }

            // Detect Guest gunfire/melee damage against non-companion mirror NPCs -> relay to Host!
            if !m.is_vehicle && !m.is_companion && !m.dead {
                let cur_hp = natives::get_entity_health(m.handle);
                if cur_hp < m.last_synced_health {
                    let dmg = m.last_synced_health - cur_hp;
                    m.last_synced_health = cur_hp;
                    if dmg > 0 && (guest_shooting || aimed_ent == Some(m.handle) || dmg >= 10) {
                        hits.push(CombatHitEvent {
                            attacker_peer: guest_peer_id,
                            target_net_id: m.net_id,
                            weapon_hash: guest_weapon,
                            damage: dmg,
                            bone_id: 0,
                            lethal: cur_hp <= 0 || natives::is_entity_dead(m.handle),
                            master_time_us: master_us,
                        });
                    }
                }
            }

            if m.dead {
                continue;
            }

            // Drive smooth natural locomotion for moving peds; teleport-snap only if drift > 4.5m or vehicle
            let cur_pos = natives::get_entity_coords(m.handle);
            let drift = cur_pos.distance(tf.pos);
            let speed = (tf.vel.x * tf.vel.x + tf.vel.y * tf.vel.y).sqrt();

            if m.is_vehicle || tf.snapped || drift > 4.5 {
                natives::set_entity_coords(m.handle, tf.pos);
                natives::set_entity_heading(m.handle, tf.heading);
                natives::set_entity_velocity(m.handle, tf.vel);
            } else if speed > 0.35 && local_us - m.last_task_us >= 250_000 {
                m.last_task_us = local_us;
                let move_ratio = (speed / 2.2).clamp(1.0, 3.0);
                let lead_pos = tf.pos.add_scaled(tf.vel, 0.35);
                natives::task_go_to_coord(m.handle, lead_pos, move_ratio);
            } else if drift > 0.35 {
                let blended = cur_pos.lerp(tf.pos, 0.28);
                natives::set_entity_coords(m.handle, blended);
                natives::set_entity_heading(m.handle, tf.heading);
            }
        }

        hits
    }

    pub fn cleanup(&mut self) {
        for (_, m) in self.entities.drain() {
            natives::delete_entity(m.handle);
            natives::remove_blip(m.blip);
        }
    }
}
