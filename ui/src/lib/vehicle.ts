// The vehicle's wheelbase, tracks and ground clearance (F-411) in the words
// of the Checks tab. The core measures the placed parts and says how far each
// is outside its limit; this file words that. Names come from the model and
// show as text (F-810).
import { listed, mm, sideName } from './collisions';
import type { VehicleSize, VehicleView } from './core';
import { t } from './i18n/index.svelte';
import { placeName } from './names.svelte';

/** One row of the Checks tab. */
export interface VehicleRow {
  key: string;
  status: 'pass' | 'warn' | 'none';
  label: string;
  detail: string;
  /** The place whose form changes where the part stands. */
  place: string | null;
}

/** What is measured, by its own name. */
const nameOf = ({ measure }: VehicleSize): string => t(`vehicle.${measure}`);

/** What a measure is, and how far that is outside its limit. */
function sizeRow(one: VehicleSize, partAt: (place: string) => string): VehicleRow {
  const row = { key: one.measure, label: nameOf(one) };
  if (one.state !== 'known') return { ...row, status: 'none', detail: t('vehicle.checking'), place: null };
  const words = { is: mm(one.mm), limit: mm(one.limit_mm), parameter: one.parameter, off: mm(Math.abs(one.off_mm ?? 0)) };
  const clearance = one.measure === 'ground_clearance';
  if (one.off_mm === null) return { ...row, status: 'pass', detail: t(clearance ? 'vehicle.clear' : 'vehicle.holds', words), place: null };
  const place = one.places[0] ?? null;
  if (clearance) {
    const what = place === null ? '' : sideName({ place, part: partAt(place), item: one.item, body: null, faces: [] });
    return { ...row, status: 'warn', detail: t('vehicle.low', { ...words, what }), place };
  }
  const way = one.off_mm > 0 ? 'more' : 'less';
  return { ...row, status: 'warn', detail: t(`vehicle.${way}`, words), place };
}

/**
 * The rows of the vehicle's measures: one for each that is known or being
 * measured, and one for all that wait for wheels. While nothing stands
 * anywhere there is none, since the row of the places says so.
 */
export function vehicleRows({ measures, left_out }: VehicleView, partAt: (place: string) => string): VehicleRow[] {
  const rows = measures.filter((one) => one.state === 'known' || one.state === 'checking').map((one) => sizeRow(one, partAt));
  const wait = measures.filter((one) => one.state === 'no_wheels');
  if (wait.length > 0) rows.push({ key: 'no_wheels', status: 'none', label: listed(wait.map(nameOf)), detail: t('vehicle.noWheels'), place: null });
  if (rows.length > 0 && left_out.length > 0) {
    const places = listed(left_out.map((place) => placeName(place, partAt(place))));
    rows.push({ key: 'left_out', status: 'none', label: t('vehicle.leftOut'), detail: t('vehicle.leftOutDetail', { places }), place: null });
  }
  return rows;
}
