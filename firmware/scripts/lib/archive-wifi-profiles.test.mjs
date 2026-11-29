import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import vm from 'node:vm'

const source = readFileSync(new URL('../../host/app/archive-settings.js', import.meta.url), 'utf8')
  .replace(/^import .*;$/gm, '').replace(/export /g, '')

test('Wi-Fi profiles migrate an existing SSID, hide passwords and fail over', () => {
  let settings = { wifi: { ssid: 'Legacy', password: 'old-secret' } }
  const connections = []
  const logged = []
  const timers = new Map()
  let nextTimer = 0
  const context = vm.createContext({
    ArrayBuffer: { fromString: value => Buffer.from(value, 'utf8') },
    getSettings: () => settings,
    changeSettings(callback) {
      const updated = structuredClone(settings)
      callback(updated)
      settings = updated
    },
    readStoredWiFiPreference: () => undefined,
    vaultSelfTest() {},
    vaultStatus: () => ({}),
    WiFi: class {
      static connect(profile) { connections.push(profile) }
    },
    Timer: {
      set(callback, ms) {
        timers.set(++nextTimer, { callback, ms })
        return nextTimer
      },
      clear(id) { timers.delete(id) },
    },
    trace: line => logged.push(line),
  })
  const run = code => vm.runInContext(code, context)
  const runTimer = ms => {
    const [id, timer] = [...timers].find(([, entry]) => entry.ms === ms)
    timers.delete(id)
    timer.callback()
  }
  vm.runInContext(source, context)
  assert.throws(() => run('saveWiFiProfile({ssid:"X",password:"short"})'), /SSID/)
  run('saveWiFiProfile({ssid:"Backup",password:"new-secret"})')
  run('saveWiFiProfile({ssid:"Legacy",password:""})')
  const status = run('JSON.stringify(wifiProfileStatus())')
  assert.deepEqual(JSON.parse(status).profiles, ['Legacy', 'Backup'])
  assert.doesNotMatch(status, /secret|password/)
  run('connectWiFiProfile({ssid:"Backup"})')
  runTimer(500)
  assert.equal(connections.at(-1).ssid, 'Backup')
  runTimer(25000)
  runTimer(3000)
  assert.equal(connections.at(-1).ssid, 'Legacy')
  assert.equal(connections.at(-1).password, 'old-secret')
  run('saveWiFiProfile({ssid:"Backup",password:"",prefer:true})')
  assert.equal(JSON.parse(run('JSON.stringify(wifiProfileStatus())')).preferred, 'Backup')
  runTimer(500)
  assert.equal(connections.at(-1).ssid, 'Backup')
  run('deleteWiFiProfile({ssid:"Backup"})')
  assert.equal(JSON.parse(run('JSON.stringify(wifiProfileStatus())')).preferred, 'Legacy')
  assert.doesNotMatch(logged.join(''), /secret|Legacy|Backup/)
})
