import test from 'node:test';
import assert from 'node:assert/strict';
import {upcoming, freshPositions} from '../public/vehicles.js';
import {modeName, text} from '../public/map-language.js';
import {readOrigin, placeFocus} from '../src/origin.js';

test('place bias needs permission and exposes only a coarse area', async () => {
    let calls = 0;
    const coords = {latitude:58.14498,longitude:7.99458,accuracy:50};
    const nav = {
        permissions:{query:async()=>({state:'prompt'})},
        geolocation:{getCurrentPosition(ok){ calls++; ok({coords,timestamp:Date.now()}); }}
    };
    assert.equal(await placeFocus(false,nav), null);
    assert.equal(calls,0);
    assert.deepEqual(await placeFocus(true,nav), {latitude:58.15,longitude:8});
    nav.permissions.query=async()=>({state:'granted'});
    assert.deepEqual(await placeFocus(false,nav), {latitude:58.15,longitude:8});
    coords.accuracy=6000;
    assert.equal(await placeFocus(false,nav), null);
    assert.equal(await placeFocus(false,{}), null);
});
import {candidate, serves, pointAt} from '../public/forecast.js';
import {approachWalk, metres, radiusPixels, watchTraveller} from '../public/location.js';
import {tilted, closestStop} from '../public/route-layer.js';

test('Athens keeps scheduled rail apart from GPS and expires the two independently', () => {
    const trips = upcoming(['metro', 'bus'].map(id => ({athens: true, id, start: 1100, end: 5000})), 1000);
    const reports = [
        {id: 'metro', estimated: true, valid_until_ms: 1500},
        {id: 'bus', estimated: false, valid_until_ms: 3000},
        {id: 'another', estimated: false, valid_until_ms: 4000}
    ];
    assert.deepEqual(freshPositions(trips, reports, 1000).map(p => p.estimated), [true, false]);
    assert.deepEqual(freshPositions(trips, reports, 1500).map(p => p.id), ['bus']);
    assert.deepEqual(freshPositions(trips, reports, 3000), []);
});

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

test('the uncertainty circle scales in metres and with zoom at the two Fulham bays', () => {
    const bay = {point:[-.19812, 51.48023], accuracy:6};
    const other = [-.19844, 51.48022];
    assert.ok(Math.abs(metres(bay.point,other)-22.2) < .3);
    assert.ok(Math.abs(radiusPixels(bay,18)-32.3) < .5);
    assert.equal(radiusPixels(bay,16)*2, radiusPixels(bay,17));
});

test('Vis meg reuses only a nearby first walk ending at the boarding point', () => {
    const first = {walk:true,path:'walk'};
    const bus = {walk:false};
    const fix = {point:[-.1947,51.48002], accuracy:8};
    const target = {point:[-.19812,51.48023]};
    const points = [fix.point,[-.195,51.4802],target.point];
    const use = (legs, bay, start) => approachWalk(legs,bay,start,()=>points);
    assert.deepEqual(use([first,bus],target,fix).points,points);
    assert.deepEqual(use([first],null,fix).points,points);
    assert.equal(use([bus,first],target,fix),undefined);
    assert.equal(use([first,bus],fix,fix),undefined);
    assert.equal(use([first,bus],target,{...fix,point:target.point}),undefined);
    assert.equal(use([first,bus],target,{...fix,accuracy:300}),undefined);
});

test('live fixes use longitude first, ignore stationary headings and end with the map', () => {
    const {signal,abort} = controller();
    let send;
    const seen = [], cleared = [];
    const geo = {
        watchPosition(fn, fail, options) {
            send = fn;
            assert.equal(options.enableHighAccuracy,true);
            return 0;
        },
        clearWatch(id) {cleared.push(id);}
    };
    watchTraveller(geo, signal, fix=>seen.push(fix), assert.fail);
    const coords = {longitude:-.19844, latitude:51.48022, accuracy:7, speed:0, heading:190};
    send({coords,timestamp:Date.now()});
    assert.deepEqual(seen[0], {point:[-.19844,51.48022],accuracy:7,heading:null});
    send({coords:{...coords,speed:1.2},timestamp:Date.now()});
    assert.equal(seen[1].heading,190);
    abort();
    send({coords,timestamp:Date.now()});
    assert.equal(seen.length,2);
    assert.deepEqual(cleared,[0]);
});

function controller() {
    const session = new AbortController();
    return {signal:session.signal, abort:()=>session.abort()};
}

test('denials, stale readings and missing location services never create a pin', () => {
    for (const issue of ['denied','stale','unavailable']) {
        const {signal,abort}=controller();
        let error,trigger,cleared=0;
        const geo=issue==='unavailable' ? undefined : {
            watchPosition(update,fail) {
                trigger = issue==='stale' ? () => update({
                    coords:{longitude:0,latitude:0,accuracy:6},timestamp:Date.now()-90000
                }) : () => fail({code:1});
                return 12;
            },
            clearWatch() {cleared++;}
        };
        watchTraveller(geo,signal,assert.fail,message=>{error=message; abort();});
        trigger?.();
        assert.match(error,issue==='denied' ? /tilgang/ : /Prøv/);
        assert.equal(cleared,geo ? 1 : 0);
    }
});

test('each explicit origin search requests one fix, rounded and without tracking metadata', async () => {
    let calls = 0;
    const geo = {
        getCurrentPosition(ok, fail, options) {
            calls++;
            assert.equal(options.enableHighAccuracy, true);
            assert.ok(options.timeout <= 15000);
            ok({timestamp:Date.now(), coords:{
                latitude:51.4800215, longitude:-.1947012, accuracy:8.5, heading:180, speed:1.5
            }});
        }
    };
    assert.deepEqual(await readOrigin(geo), {latitude:51.48002,longitude:-.19470,accuracy:9});
    assert.equal(calls,1);
    await readOrigin(geo);
    assert.equal(calls,2);
});

test('missing access, stale or inaccurate fixes cannot become search origins', async () => {
    await assert.rejects(readOrigin(null), /nettlesaren/);
    await assert.rejects(readOrigin({getCurrentPosition(ok,fail){ fail({code:1}); }}),/tilgang/);
    for (const [age, accuracy] of [[0,900],[40000,10],[0,NaN]]) {
        const geo = {getCurrentPosition(ok) {
            ok({timestamp:Date.now()-age, coords:{latitude:51.48,longitude:-.19,accuracy}});
        }};
        await assert.rejects(readOrigin(geo),/usikker/);
    }
});

test('map modes and location prompts follow the UI language without changing trip keys', async () => {
    const prev = globalThis.document;
    try {
        globalThis.document = {documentElement:{lang:'sw'}};
        assert.equal(modeName('Buss'), 'Basi');
        assert.equal(modeName('Trikk'), 'Tramu');
        assert.equal(modeName('Metro'), 'Metro');
        await assert.rejects(readOrigin(null), /Kivinjari hiki/);
        await assert.rejects(readOrigin({getCurrentPosition: (_, fail) => fail({code:1})}), /Ruhusu Kyss/);
        globalThis.document.documentElement.lang = 'sw-KE-x-sheng';
        assert.equal(modeName('Buss'), 'Bus');
        assert.equal(modeName('Bane'), 'Tram');
        assert.equal(text('Innstilt', 'Imefutwa'), 'Imefutwa');
        assert.equal(text('Vis meg', 'Nionyeshe', 'Niko wapi?'), 'Niko wapi?');
        await assert.rejects(readOrigin({getCurrentPosition: (_, fail) => fail({code:1})}), /Ruhusu Kyss/);
        globalThis.document.documentElement.lang = 'sw-KE';
        assert.equal(modeName('Buss'), 'Basi');
        globalThis.document.documentElement.lang = 'nn';
        assert.equal(modeName('Buss'), 'Buss');
        await assert.rejects(readOrigin(null), /Denne nettlesaren/);
    } finally {
        if (prev === undefined) delete globalThis.document;
        else globalThis.document = prev;
    }
});
