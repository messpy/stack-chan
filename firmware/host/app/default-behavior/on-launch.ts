import type { StackchanAppBehavior } from 'app-behavior'
import { waitForStartupChoice } from 'app-default-behavior/startup-choice'
import Modules from 'modules'
import { loadPreferenceConfig } from 'loadPreference'
import { startSetupMode } from 'setup-mode'
import { showStartupSplash } from 'startup-splash'
import Timer from 'timer'

function startupLog(message: string) {
  try {
    trace(message)
  } catch {
    // Startup remains available in test and recovery environments without trace.
  }
}

export const onLaunch: NonNullable<StackchanAppBehavior['onLaunch']> = async () => {
  while (true) {
    let archive: { openStartupWifi?: () => Promise<void> } | undefined
    try {
      if (Modules.has('lan-archive')) archive = Modules.importNow('lan-archive') as typeof archive
    } catch {
      startupLog('[startup] StackChan WiFi option unavailable; continuing normal startup\n')
    }
    let enableWiFi = false
    try {
      enableWiFi = loadPreferenceConfig().ui?.startupWifiAtBoot !== 'false' && !!archive?.openStartupWifi
    } catch {
      startupLog('[startup] StackChan WiFi preference could not be read; option hidden\n')
    }
    startupLog('[startup] StackChan WiFi quick-connect option ' + (enableWiFi ? 'enabled' : 'disabled') + '\n')
    const startupChoice = await waitForStartupChoice<ReturnType<typeof showStartupSplash>>({
      timer: Timer,
      showStartupSplash,
      enableMods: Modules.has('mod-manager'),
      enableWiFi,
    })
    if (startupChoice.choice === 'boot') return true
    if (startupChoice.choice === 'wifi') {
      startupLog('[startup] StackChan WiFi quick-connect selected\n')
      await archive?.openStartupWifi?.()
      continue
    }
    if (startupChoice.choice === 'mods') {
      const startModManager = Modules.importNow('mod-manager') as (
        application: ReturnType<typeof showStartupSplash>,
      ) => Promise<'back'>
      await startModManager(startupChoice.application)
      continue
    }
    const setupChoice = await startSetupMode(startupChoice.application)
    if (setupChoice === 'boot') return true
  }
}
