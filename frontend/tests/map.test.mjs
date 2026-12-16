import test from 'node:test';
import assert from 'node:assert/strict';
import {tilted, closestStop} from '../public/route-layer.js';

test('a pinch near street level keeps the last perspective until the opposite threshold', () => {
    let active = false;
    const zooms = [12, 14.5, 14.6, 14.45, 13.7, 13.69, 14, 15];
    assert.deepEqual(zooms.map(z => (active = tilted(z, active))),
        [false, false, true, true, true, false, false, true]);
});

test('map taps choose the nearest identified stop, never the walking endpoint or a distant stop', () => {
    const map = {
        queryRenderedFeatures: () => [[2, 1], [10, 5], [5, 3], [6, 4]].map((coordinates, index) =>
            ({properties: {index}, geometry: {coordinates}})),
        project: ([x, y]) => ({x, y})
    };
    const ids = [null, 'A', 'B', 'C'];
    assert.equal(closestStop(map, {x: 2, y: 1}, ids), 'B');
    assert.equal(closestStop(map, {x: 7, y: 4}, ids), 'C');
    assert.equal(closestStop(map, {x: 25, y: 10}, ids), undefined);
});
