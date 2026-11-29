import assert from 'node:assert/strict'
import {test} from 'node:test'
import {createIRRemote} from '../../host/app/archive-ir.js'

function setup(builtIn, settings) {
  let state = settings
  let received
  const calls = []
  const remote = createIRRemote({
    read: () => state,
    save: value => { state = value },
    builtIn,
    backend: {
      receiveStart: pin => calls.push(['rx', pin]),
      receivePoll: () => received,
      transmit: (pin, pulses, carrier) => calls.push(['tx', pin, [...new Uint16Array(pulses)], carrier]),
      close: () => calls.push(['close']),
    },
  })
  return {remote, calls, receive: pulses => { received = new Uint16Array(pulses).buffer }}
}

test('StackChan learns and replays through the built-in pins without setup', () => {
  const {remote, calls, receive} = setup(true)
  const pulses = [9000, 4500, 560, 560, 560]
  assert.equal(remote.status().mode, 'builtin')
  remote.learn({id:'tv', label:'TV'})
  receive(pulses)
  remote.tick()
  assert.equal(remote.status().learning, null)
  remote.send('tv')
  assert.deepEqual(calls, [['rx', 10], ['tx', 5, pulses, 38000]])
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
