// @description Moves the call ping from under the call timer to underneath your name in the bottom left corner.
// @version 1.1.0
// @author DavidHiFi
// @platform windows
// @permissions discord
"use strict";

// The ping readout Discord draws under the call timer is its PingChip view.
// This plugin hides that chip; the reading underneath your name is drawn by
// Sunbird's own user panel (it polls voice_state and lays the text under the
// account row), because rows patchView draws around PanelView land at that
// view's root, not under the name.
//
// Hiding a named Discord view (patchView) exists only on the JavaScript
// side, so this part stays a script plugin.

(() => {
  const settings = phoenix.settings.define({
    movePing: {
      type: "switch",
      title: "Move the ping under your name",
      description: "Hides the ping under the call timer. Sunbird draws it underneath your name in the bottom left corner instead.",
      default: true,
      onChange: () => apply(),
    },
  });

  const log = phoenix.log;
  let running = true;
  let hideChip = null;

  function stop() {
    if (hideChip) {
      hideChip();
      hideChip = null;
    }
  }

  function apply() {
    stop();
    if (!running || settings.movePing === false) return;
    try {
      hideChip = phoenix.ui.patchView("PingChip", { hidden: true });
    } catch (err) {
      log.info(`hc-ping-under-name: PingChip patch failed: ${err}`);
    }
  }

  phoenix.onUnload(() => {
    running = false;
    stop();
  });

  apply();
})();
