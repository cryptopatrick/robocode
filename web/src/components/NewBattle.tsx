import { useState } from 'react';
import { RATIOS, ratioSize } from '../wasm';
import type { BulletMode, TankSpeed } from '../recording';
import { TANKS, TANK_IDS, defaultTank, type TankId } from '../tanks/defs';

export interface BattleSetup {
  robots: string[];
  /** One full tank id per robot, same order as `robots`. */
  tanks: TankId[];
  width: number;
  height: number;
  maxTurns: number;
  urban: boolean;
  /** Buildings block the radar. Only ever true with `urban`. */
  radarRealism: boolean;
  bullets: BulletMode;
  /** Top speed: realistic (70 km/h), classic (Robocode's 216 km/h) or km/h. */
  tankSpeed: TankSpeed;
}

const field =
  'rounded-md border border-slate-300 bg-white px-2 py-1 text-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-600';

interface Props {
  names: string[];
  onRun: (setup: BattleSetup) => void;
  /** Sizes come from the engine; tests pass a stub. */
  sizeOf?: (ratio: string) => [number, number];
  ratios?: readonly string[];
}

export default function NewBattle({ names, onRun, sizeOf = ratioSize, ratios = RATIOS }: Props) {
  const [robots, setRobots] = useState<string[]>(['Tactician', 'Circler']);
  const [tanks, setTanks] = useState<TankId[]>([defaultTank(0), defaultTank(1)]);
  const [arena, setArena] = useState(ratios[0]);
  const [maxTurns, setMaxTurns] = useState(5000);
  const [urban, setUrban] = useState(false);
  const [radarRealism, setRadarRealism] = useState(false);
  const [bullets, setBullets] = useState<BulletMode>('realistic');
  const [speedMode, setSpeedMode] = useState<'realistic' | 'classic' | 'custom'>('realistic');
  const [kmh, setKmh] = useState(100);

  const setTank = (i: number, id: TankId) => setTanks(tanks.map((t, j) => (j === i ? id : t)));

  const setRobot = (i: number, name: string) => setRobots(robots.map((r, j) => (j === i ? name : r)));

  return (
    <form
      className="flex flex-wrap items-end gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        const [width, height] = sizeOf(arena);
        const tankSpeed: TankSpeed = speedMode === 'custom' ? Math.min(216, Math.max(1, kmh)) : speedMode;
        onRun({ robots, tanks, width, height, maxTurns, urban, radarRealism: urban && radarRealism, bullets, tankSpeed });
      }}
    >
      {robots.map((r, i) => (
        <label key={i} className="flex flex-col gap-1 text-xs text-slate-600">
          Robot {i + 1}
          <span className="flex items-center gap-1">
            <select className={field} value={r} onChange={(e) => setRobot(i, e.target.value)}>
              {names.map((n) => (
                <option key={n}>{n}</option>
              ))}
            </select>
            <select
              className={field}
              aria-label={`Tank for robot ${i + 1}`}
              value={tanks[i]}
              onChange={(e) => setTank(i, e.target.value as TankId)}
            >
              {TANK_IDS.map((id) => (
                <option key={id} value={id}>
                  {TANKS[id].name}
                </option>
              ))}
            </select>
            {robots.length > 2 && (
              <button
                type="button"
                className="rounded px-1.5 text-slate-500 hover:text-slate-900 focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-600"
                aria-label={`Remove robot ${i + 1}`}
                onClick={() => {
                  setRobots(robots.filter((_, j) => j !== i));
                  setTanks(tanks.filter((_, j) => j !== i));
                }}
              >
                ×
              </button>
            )}
          </span>
        </label>
      ))}
      {robots.length < 4 && (
        <button
          type="button"
          className="rounded-md border border-dashed border-slate-400 px-3 py-1 text-sm text-slate-600 hover:border-slate-700 hover:text-slate-900 focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-600"
          onClick={() => {
            setRobots([...robots, names[0] ?? 'SittingDuck']);
            setTanks([...tanks, defaultTank(robots.length)]);
          }}
        >
          Add robot
        </button>
      )}
      <label className="flex flex-col gap-1 text-xs text-slate-600">
        Ratio
        <select className={field} value={arena} onChange={(e) => setArena(e.target.value)}>
          {ratios.map((r) => {
            const [w, h] = sizeOf(r);
            return (
              <option key={r} value={r}>
                {`${r} · ${w} × ${h}`}
              </option>
            );
          })}
        </select>
      </label>
      <label className="flex flex-col gap-1 text-xs text-slate-600">
        Bullets
        <select className={field} value={bullets} onChange={(e) => setBullets(e.target.value as BulletMode)}>
          <option value="realistic">Realistic</option>
          <option value="arcade">Arcade</option>
        </select>
      </label>
      <label className="flex flex-col gap-1 text-xs text-slate-600">
        Tank speed
        <select
          className={field}
          value={speedMode}
          onChange={(e) => setSpeedMode(e.target.value as 'realistic' | 'classic' | 'custom')}
        >
          <option value="realistic">Realistic (70 km/h)</option>
          <option value="classic">Classic (216 km/h)</option>
          <option value="custom">Custom</option>
        </select>
      </label>
      {speedMode === 'custom' && (
        <label className="flex flex-col gap-1 text-xs text-slate-600">
          Top speed (km/h)
          <input
            className={`${field} w-20 tabular-nums`}
            type="number"
            min={1}
            max={216}
            value={kmh}
            onChange={(e) => setKmh(Number(e.target.value))}
          />
        </label>
      )}
      <label className="flex items-center gap-2 text-xs text-slate-600">
        <input type="checkbox" checked={urban} onChange={(e) => setUrban(e.target.checked)} />
        Urban (buildings block tanks and bullets)
      </label>
      {urban && (
        <label className="flex items-center gap-2 text-xs text-slate-600">
          <input type="checkbox" checked={radarRealism} onChange={(e) => setRadarRealism(e.target.checked)} />
          Radar realism (buildings block the radar)
        </label>
      )}
      <label className="flex flex-col gap-1 text-xs text-slate-600">
        Turn limit
        <input
          className={`${field} w-24 tabular-nums`}
          type="number"
          min={1}
          max={20000}
          value={maxTurns}
          onChange={(e) => setMaxTurns(Number(e.target.value))}
        />
      </label>
      <button
        type="submit"
        className="rounded-md bg-sky-700 px-4 py-1.5 text-sm font-semibold text-white hover:bg-sky-800 focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-600 focus-visible:ring-offset-2"
      >
        Run battle
      </button>
    </form>
  );
}
