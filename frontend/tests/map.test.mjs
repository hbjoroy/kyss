import test from 'node:test';
import assert from 'node:assert/strict';
import {candidate, serves, pointAt} from '../public/forecast.js';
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

test('an estimate follows the bend, stops at the next stop and expires', () => {
    const path=[[0,0],[0,.623],[1,.623]];
    const e={generated_ms:0,arrival_ms:60000,expires_ms:70000,travel_ms:60000};
    assert.deepEqual(pointAt(path,e,30000),path[1]);
    assert.deepEqual(pointAt(path,e,65000),path[2]);
    assert.deepEqual(pointAt(path,{...e,arrival_ms:65000},31000,.5),path[1]);
    assert.equal(pointAt(path,e,70000),null);
    assert.equal(pointAt(path,{...e,expires_ms:120000},100),null);
});

test('only one close, identified departure at this bay and on this line qualifies', () => {
    const ride={from:'A',to:'B',line:'211',start:120000};
    const a={line:'211',stop:'A',expected:new Date(121000).toISOString(),vehicle:'run1'};
    const b={...a,stop:'B'};
    assert.equal(candidate(ride,[a,b]),'run1');
    for(const change of [{line:'295'},{vehicle:null},{stop:'D'},{expected:new Date(1000).toISOString()}]){
        assert.equal(candidate(ride,[{...a,...change}]),null);
    }
    assert.equal(candidate(ride,[a,{...a,vehicle:'run2'}]),null);
    assert.ok(serves(ride,'run1',[a,b]));
    assert.ok(!serves(ride,'run1',[b,a]));
    assert.ok(!serves(ride,'run1',[a,{...b,vehicle:'run2'}]));
});
