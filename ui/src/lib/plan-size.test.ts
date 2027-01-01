import { expect, test } from 'vitest';
import type { PlanInput } from './core';
import { onlySetsSizes, withoutSize } from './plan-size';

const plan: PlanInput = {
  parameters: [
    { name: 'floor', value: '240 mm' },
    { name: 'floor_t', value: '3 mm' },
    { name: 'half', value: 'floor / 2 - floor_t' },
  ],
  components: [
    { part: 'motor', component: 'user-motor', at_mm: [{ expr: 'floor / 2 - 10 mm' }, 0, { expr: 'floor_t' }], turn_deg: [0, 0, 90] },
    { part: 'battery', component: 'user-battery', space: 'bay' },
  ],
  spaces: [{ name: 'bay', from_mm: [0, -20, { expr: 'floor_t' }], to_mm: [{ expr: 'floor' }, 20, { expr: 'floor_t + 30 mm' }] }],
  steps: ['Make the floor'],
  assertions: [],
};

test('a size that is taken out leaves its number where the plan used it (F-204)', () => {
  const left = withoutSize(plan, 'floor');
  expect(left.parameters).toEqual([
    { name: 'floor_t', value: '3 mm' },
    { name: 'half', value: '(240 mm) / 2 - floor_t' },
  ]);
  expect(left.components).toEqual([
    { ...plan.components![0], at_mm: [{ expr: '(240 mm) / 2 - 10 mm' }, 0, { expr: 'floor_t' }] },
    plan.components![1],
  ]);
  expect(left.spaces).toEqual([{ ...plan.spaces![0], to_mm: [{ expr: '240 mm' }, 20, { expr: 'floor_t + 30 mm' }] }]);
  const none = withoutSize(withoutSize(left, 'floor_t'), 'half');
  expect(none.parameters).toEqual([]);
  expect(none.components![0]!.at_mm).toEqual([{ expr: '(240 mm) / 2 - 10 mm' }, 0, { expr: '3 mm' }]);
  expect(none.spaces![0]!.to_mm).toEqual([{ expr: '240 mm' }, 20, { expr: '(3 mm) + 30 mm' }]);
});

test('a plan without the size stays as it is', () => {
  expect(withoutSize(plan, 'width')).toBe(plan);
});

test('a plan that only sets sizes needs no other check', () => {
  expect(onlySetsSizes({ ...plan, tools: ['set_parameter@1'] })).toBe(true);
  expect(onlySetsSizes(plan)).toBe(false);
  expect(onlySetsSizes({ ...plan, tools: [] })).toBe(false);
  expect(onlySetsSizes({ ...plan, tools: ['set_parameter', 'create_part'] })).toBe(false);
  expect(onlySetsSizes({ ...plan, parameters: [], tools: ['set_parameter'] })).toBe(false);
});
