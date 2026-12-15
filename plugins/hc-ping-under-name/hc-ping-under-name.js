// @description Moves the call ping from under the call timer to underneath your name in the bottom left corner.
// @version 1.0.0
// @author DavidHiFi
// @platform windows
// @permissions discord
"use strict";

// The ping readout Discord draws under the call timer is its PingChip view,
// and the account row at the foot of the channel list renders through
// discord_desktop::ui::user_panel_view::PanelView. This plugin hides the chip
// and draws the same reading after PanelView, so it lands directly underneath
// your name. The reading comes from the client's own voice_state command,
// the same one the Rust voice interface reads ping from.
//
// This is a script plugin because drawing around a named Discord view
// (patchView) exists only on the JavaScript side; the Rust plugin interface
// has no way to hide PingChip or to draw under the account row.

(() => {
  const settings = phoenix.settings.define({
    movePing: {
      type: "switch",
      title: "Move the ping under your name",
      description: "Hides the ping under the call timer and shows it underneath your name in the bottom left corner instead.",
      default: true,
      onChange: () => apply(),
    },
    refreshMs: {
      type: "number",
      title: "How often to read the ping (ms)",
      description: "How often the ping underneath your name is refreshed while you are in a call.",
      default: 5000,
    },
  });

  const log = phoenix.log;
  let running = true;
  let generation = 0;
  let hideChip = null;
  let belowName = null;
  let shown = null;

  function stop() {
    if (hideChip) {
      hideChip();
      hideChip = null;
    }
    if (belowName) {
      belowName();
      belowName = null;
    }
    shown = null;
  }

  function refreshMs() {
    const ms = Math.round(Number(settings.refreshMs) || 5000);
    return Math.max(2000, Math.min(30000, ms));
  }

  async function tick() {
    if (!running || !belowName) return;
    let text = "";
    try {
      const state = await phoenix.discord.command("voice_state", {});
      if (
        state &&
        state.connected &&
        state.channel_id &&
        typeof state.ping_ms === "number" &&
        Number.isFinite(state.ping_ms) &&
        state.ping_ms >= 0
      ) {
        text = `Ping ${Math.round(state.ping_ms)} ms`;
      }
    } catch (err) {
      log.info(`hc-ping-under-name: voice_state failed: ${err}`);
    }
    if (text !== shown) {
      shown = text;
      belowName.update({ after: text === "" ? undefined : text });
    }
  }

  async function loop(gen) {
    while (running && gen === generation) {
      await tick();
      await phoenix.sleep(refreshMs());
    }
  }

  function apply() {
    generation += 1;
    stop();
    if (!running || settings.movePing === false) return;
    try {
      hideChip = phoenix.ui.patchView("PingChip", { hidden: true });
    } catch (err) {
      log.info(`hc-ping-under-name: PingChip patch failed: ${err}`);
      return;
    }
    try {
      belowName = phoenix.ui.patchView("discord_desktop::ui::user_panel_view::PanelView", { after: undefined });
    } catch (err) {
      log.info(`hc-ping-under-name: PanelView patch failed: ${err}`);
      hideChip();
      hideChip = null;
      return;
    }
    loop(generation);
  }

  phoenix.onUnload(() => {
    running = false;
    generation += 1;
    stop();
  });

  apply();
})();
