// The bomb in play: its fuse spits and hisses, the edge sets it off and the flat of the blade bats it away.
import { Color, Vector3 } from "three";
import { seeded } from "../random";
import type { Kit } from "../types";
import type { Bodies, Body } from "./bodies";
import { BOMB_GROW, FUSE } from "./bomb";
import type { Juice } from "./juice";
import type { Splash } from "./splash";
import type { Wet } from "./wet";

/** Cosine of 65 degrees: further off the edge than that, the flat of the blade does the hitting. */
const FLAT = 0.42;

interface Parts {
  bodies: Bodies;
  juice: Juice;
  splash: Splash;
  wet: Wet;
}

export interface Blast {
  fuses(dt: number): void;
  /** True when it went off. */
  strike(bomb: Body, hand: number, swing: Vector3, speed: number, doubled: number): boolean;
}

export function createBlast(kit: Kit, { bodies, juice, splash, wet }: Parts): Blast {
  const random = seeded(17);
  const smoke = new Color(0x1a1620);
  const spark = new Color(0xffa030);
  const fire = [new Color(0xfff0b0), new Color(0xffa018), new Color(0xe8340a)];
  const iron = new Color(0x14121a);
  const edge = new Vector3();
  const across = new Vector3();
  const flat = new Vector3();
  const velocity = new Vector3();
  const at = new Vector3();
  let hissing = 0;

  const explode = (bomb: Body): void => {
    bomb.live = false;
    wet.flash();
    for (const body of bodies.list) {
      if (!body.live) continue;
      across.subVectors(body.at, bomb.at).setY(0.25).normalize();
      body.velocity.copy(across).multiplyScalar(4 + random() * 2);
      body.spin = 9;
      body.cool = 9;
    }
    const scatter = (speed: number): Vector3 =>
      velocity.set(random() - 0.5, random() - 0.4, random() - 0.5).multiplyScalar(speed);
    // A ball of fire, black smoke rolling out of it, shards of iron and a rain of sparks.
    for (let i = 0; i < 22; i++)
      juice.puff(bomb.at, scatter(4.5), smoke, 0.19, 1 + random() * 0.9, 0.95);
    for (let i = 0; i < 18; i++)
      juice.puff(bomb.at, scatter(3.5), fire[i % 3]!, 0.2, 0.22 + random() * 0.25, 1);
    for (let i = 0; i < 24; i++) juice.drop(bomb.at, scatter(9), iron, 0.014 + random() * 0.02);
    splash.burst(bomb.at, spark, 90, 5, 0, 2.5);
    kit.points.miss();
    kit.arena.miss();
    kit.effects.play("boom", 1, 0, 1.2);
    kit.effects.play("ring", 0.5, 0.12, 2.4);
    kit.music.hush(1);
    kit.buzz(0, "crunch", 1);
    kit.buzz(1, "crunch", 1);
  };

  return {
    fuses(dt) {
      hissing -= dt;
      for (const body of bodies.list) {
        if (!body.live || !body.bomb) continue;
        if (random() < dt * 45) {
          at.copy(FUSE).multiplyScalar(BOMB_GROW).applyQuaternion(body.turn).add(body.at);
          velocity.set(random() - 0.5, random() * 0.9, random() - 0.5).multiplyScalar(0.9);
          juice.drop(at, velocity, spark, 0.0045 + random() * 0.0045, 0, 1.8);
        }
        if (hissing <= 0) {
          hissing = 0.4;
          kit.effects.play("fuse", 0.5);
        }
      }
    },
    strike(bomb, hand, swing, speed, doubled) {
      const sword = kit.swords.list[hand]!;
      edge.subVectors(sword.tip, sword.base).normalize();
      across.copy(swing).addScaledVector(edge, -swing.dot(edge)).normalize();
      flat.set(1, 0, 0).applyQuaternion(sword.turn);
      if (Math.abs(across.dot(flat)) >= FLAT) {
        explode(bomb);
        return true;
      }
      // Up and back towards the wall, where it can be watched going.
      bomb.velocity.copy(swing).multiplyScalar(Math.min(1.8, 0.6 + speed * 0.15));
      bomb.velocity.z -= 3;
      bomb.velocity.y += 2;
      bomb.spin = 11;
      bomb.cool = 1.5;
      kit.points.hit(0.9, 80 * doubled, bomb.at);
      kit.effects.play("knock", 0.9, 0, 1.5);
      kit.effects.play("ring", 0.35, 0, 0.6);
      // A bright knock where steel met iron.
      for (let i = 0; i < 6; i++)
        juice.puff(bomb.at, velocity.set(0, 0, 0), fire[i % 2]!, 0.12 + i * 0.02, 0.2, 0.9);
      splash.burst(bomb.at, spark, 40, 2.8, 0, 2.5);
      kit.buzz(hand, "hit");
      return false;
    },
  };
}
