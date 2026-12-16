import test from 'node:test';
import assert from 'node:assert/strict';
import {tilted} from '../public/route-layer.js';

test('a pinch near street level keeps the last perspective until the opposite threshold', () => {
    let active = false;
    const zooms = [12, 14.5, 14.6, 14.45, 13.7, 13.69, 14, 15];
    assert.deepEqual(zooms.map(z => (active = tilted(z, active))),
        [false, false, true, true, true, false, false, true]);
});
