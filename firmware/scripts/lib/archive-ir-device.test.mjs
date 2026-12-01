import assert from 'node:assert/strict'
import {test} from 'node:test'
import {createIRRemote} from '../../host/app/archive-ir.js'

function setup(builtIn, settings, failStart) {
  let state = settings
  let received
  const calls = []; const indicator=[]; const logs=[]; let time=0
  const remote = createIRRemote({
    read: () => state,
    save: value => { state = value },
    builtIn, now:()=>time, onWaiting:value=>indicator.push(value), log:value=>logs.push(value),
    backend: {
      receiveStart: (pin,trace) => {if(failStart)throw Error('IR receiver setup failed (258)');calls.push(trace?['rx-trace',pin]:['rx',pin])},
      receivePoll: () => received,
      transmit: (pin, pulses, carrier) => calls.push(['tx', pin, [...new Uint16Array(pulses)], carrier]),
      close: () => calls.push(['close']),
    },
  })
  return {remote, calls, indicator, logs, advance:ms=>{time+=ms}, receiveTrace:pulses=>{received=new Int32Array(pulses).buffer}, receive: pulses => { received = new Uint16Array(pulses).buffer }}
}

test('StackChan learns and replays through the built-in pins without setup', () => {
  const {remote, calls, receive, indicator} = setup(true)
  const pulses = [9000, 4500, 560, 560, 560]
  assert.equal(remote.status().mode, 'builtin')
  remote.learn({id:'tv', label:'TV'})
  receive(pulses)
  remote.tick()
  assert.equal(remote.status().learning, null)
  remote.send('tv')
  assert.deepEqual(calls, [['rx', 10], ['close'], ['tx', 5, pulses, 38000]])
  assert.deepEqual(indicator,[true,false])
  assert.equal(remote.status().lastReception.state,'saved')
})

test('legacy external wiring stays selected and built-in selection retains recordings', () => {
  const command = {id:'tv', label:'TV', pulses:[9000,4500,560], carrier:38000}
  const {remote, calls} = setup(true, {configured:true, tx:1, rx:2, commands:[command]})
  assert.equal(remote.status().mode, 'external')
  remote.send('tv')
  assert.equal(calls[0][1], 1)
  assert.throws(() => remote.configure({mode:'builtin'}), /内蔵IR/)
  const status = remote.configure({mode:'builtin', confirmed:true})
  assert.equal(status.mode, 'builtin')
  assert.equal(status.commands[0].id, command.id)
})

test('generic CoreS3 does not actuate a built-in pin', () => {
  const {remote, calls} = setup(false)
  assert.equal(remote.status().configured, false)
  assert.throws(() => remote.configure({mode:'builtin', confirmed:true}), /内蔵IR/)
  assert.throws(() => remote.learn({id:'tv', label:'TV'}), /外付け/)
  assert.deepEqual(calls, [])
})

test('receiver indication stops on timeout and cancellation, and stays off on setup failure',()=>{
  const {remote,indicator,advance}=setup(true);
  remote.learn({id:'tv',label:'TV'});
  assert.equal(remote.status().learning.remainingSeconds,10);
  advance(3001);
  assert.equal(remote.status().learning.remainingSeconds,7);
  advance(7000);remote.tick();
  assert.equal(remote.status().lastReception.state,'timeout');
  assert.deepEqual(indicator,[true,false]);
  remote.learn({id:'tv',label:'TV'});remote.cancel();
  assert.equal(remote.status().lastReception.state,'cancelled');
  assert.deepEqual(indicator,[true,false,true,false]);

  const failed=setup(true,undefined,true);
  assert.throws(()=>failed.remote.learn({id:'tv',label:'TV'}),/受信を開始できません/);
  assert.equal(failed.remote.status().learning,null);
  assert.deepEqual(failed.indicator,[]);
  assert.match(failed.logs[0],/sdkCode=258/);
});

test('NEC repeat-only frames do not replace a learned button',()=>{
  const original={id:'tv',label:'TV',pulses:[9000,4500,560,1690,560],carrier:38000};
  const {remote,calls,receive,indicator}=setup(true,{commands:[original]});
  remote.learn({id:'tv',label:'TV'});
  receive([9000,2250,560]);remote.tick();
  assert.equal(remote.status().commands[0].pulseCount,original.pulses.length);
  assert.ok(remote.status().learning);
  assert.deepEqual(calls,[['rx',10],['rx',10]]);
  assert.deepEqual(indicator,[true]);
  receive([9000,4500,560,560,560,1690,560]);remote.tick();
  assert.equal(remote.status().lastReception.state,'saved');
  assert.equal(remote.status().commands[0].pulseCount,7);
  assert.deepEqual(indicator,[true,false]);

  const legacy=setup(true,{commands:[{...original,pulses:[9000,2250,560,15000]}]});
  assert.equal(legacy.remote.status().commands[0].repeatOnly,true);
  assert.throws(()=>legacy.remote.send('tv'),/学習し直してください/);
  assert.deepEqual(legacy.calls,[]);
});

test('export returns only the selected stored signal without actuating hardware',()=>{
  const pulses=[9000,4500,560,1690,560];
  const {remote,calls}=setup(true,{commands:[{id:'power',label:'TV',phrase:'電源を操作して',carrier:38000,pulses}]});
  const exported=remote.exportSignal('power');
  assert.deepEqual(exported,{id:'power',carrierHz:38000,pulsesUs:pulses});
  exported.pulsesUs[0]=1;
  assert.equal(remote.exportSignal('power').pulsesUs[0],9000);
  assert.throws(()=>remote.exportSignal('missing'));
  assert.deepEqual(calls,[]);
});

test('extended receive trace captures inter-frame gaps without changing stored buttons',()=>{
  const learned={id:'tv',label:'TV',pulses:[9000,4500,560],carrier:38000};
  const {remote,calls,indicator,receiveTrace}=setup(true,{commands:[learned]});
  const intervals=[2000,-1000,5500,-1000,500,-32000,2000,-1000,5500,-1000,500];
  assert.equal(remote.startTrace().state,'waiting');
  assert.throws(()=>remote.send('tv'),/学習が終わって/);
  receiveTrace(intervals);remote.tick();
  assert.deepEqual(remote.traceStatus(),{state:'captured',idleThresholdUs:150000,tickUs:10,rawSignedUs:intervals});
  assert.deepEqual(remote.exportSignal('tv').pulsesUs,learned.pulses);
  assert.deepEqual(calls,[['rx-trace',10],['close']]);
  assert.deepEqual(indicator,[true,false]);
});
