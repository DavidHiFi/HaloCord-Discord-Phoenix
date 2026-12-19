// @description Reveal spoilers from the message menu, with an optional double-click shortcut and automatic reveal. Only this device changes.
// @version 0.3.0
// @author DavidHiFi
// @permissions gateway messages discord

// Ported from Vencord's RevealAllSpoilers. The script host exposes message
// double-clicks without a spoiler target or modifier keys.

(() => {
  "use strict";

  /// Discord's attachment flag for a spoiler.
  const SPOILER_FLAG = 8;
  const SPOILER_TEXT = /\|\|([\s\S]+?)\|\|/g;

  const settings = phoenix.settings.define({
    label: {
      type: "text",
      title: "Menu row name",
      description: "What the row on the message menu says.",
      default: "Reveal Spoilers",
      onChange: () => addRow(),
    },
    attachments: { type: "switch", title: "Reveal images and files too", description: "Also uncover attachments marked as spoilers, not just spoiler text.", default: true },
    revealNew: {
      type: "switch",
      title: "Reveal all spoilers automatically",
      description: "Reveal spoilers as chat messages load, arrive or are edited. Reopen a chat that is already on screen.",
      default: false,
    },
    doubleClick: {
      type: "switch",
      title: "Double-click a message to reveal spoilers",
      description: "Reveal spoilers in the message you double-click on desktop.",
      default: false,
      onChange: () => syncDoubleClick(),
    },
  });

  function hasSpoilerText(content) {
    return typeof content === "string" && /\|\|[\s\S]+?\|\|/.test(content);
  }

  function isSpoilerAttachment(attachment) {
    if (!attachment) return false;
    const name = typeof attachment.filename === "string" ? attachment.filename : "";
    return name.startsWith("SPOILER_") || ((attachment.flags | 0) & SPOILER_FLAG) !== 0;
  }

  function hasSpoiler(message) {
    if (!message) return false;
    if (hasSpoilerText(message.content)) return true;
    return !!settings.attachments && Array.isArray(message.attachments) && message.attachments.some(isSpoilerAttachment);
  }

  function uncoverAttachment(attachment) {
    if (!isSpoilerAttachment(attachment)) return attachment;
    const copy = { ...attachment };
    if (typeof copy.filename === "string" && copy.filename.startsWith("SPOILER_")) copy.filename = copy.filename.slice("SPOILER_".length);
    if (typeof copy.flags === "number") copy.flags &= ~SPOILER_FLAG;
    copy.spoiler = false;
    return copy;
  }

  /// The message with its spoilers uncovered, or nothing when it had none.
  function uncover(message) {
    if (!hasSpoiler(message)) return undefined;
    const copy = { ...message };
    if (typeof copy.content === "string") copy.content = copy.content.replace(SPOILER_TEXT, "$1");
    if (settings.attachments && Array.isArray(copy.attachments)) copy.attachments = copy.attachments.map(uncoverAttachment);
    return copy;
  }

  /// How many of a chat's newest messages the whole-chat row goes through.
  const CHAT_MESSAGES = 500;

  let removeRow = null;
  let removeDoubleClick = null;

  function revealMessage(message) {
    const shown = uncover(message);
    if (shown && !phoenix.messages.updateLocal(shown)) {
      phoenix.ui.toast("Reveal All Spoilers: this Discord build cannot redraw messages");
    }
  }

  function syncDoubleClick() {
    if (settings.doubleClick && typeof phoenix.ui.onEvent === "function") {
      if (!removeDoubleClick) {
        removeDoubleClick = phoenix.ui.onEvent("rowDoubleTap", (ctx) => revealMessage(ctx.message));
      }
    } else if (removeDoubleClick) {
      removeDoubleClick();
      removeDoubleClick = null;
    }
  }

  function channelFor(ctx) {
    return ctx.channelId || ctx.message?.channel_id;
  }

  async function revealChat(channelId) {
    if (!channelId || !phoenix.stores) return;
    const start = String(channelId).padStart(20, "0");
    let rows = [];
    try {
      rows = await phoenix.stores.sql(
        `select cast(v as text) as v from messages where k >= ? and k < ? order by k desc limit ${CHAT_MESSAGES}`,
        `${start}:`,
        `${start};`,
      );
    } catch {
      phoenix.ui.toast("Reveal All Spoilers: could not read this chat's messages");
      return;
    }
    let shown = 0;
    for (const row of rows || []) {
      let message;
      try {
        message = uncover(JSON.parse(row.v));
      } catch {
        continue;
      }
      if (message && phoenix.messages.updateLocal(message)) shown++;
    }
    phoenix.ui.toast(shown ? `Revealed spoilers in ${shown} message${shown === 1 ? "" : "s"}` : "Reveal All Spoilers: no spoilers found in this chat");
  }

  function addRow() {
    if (removeRow) removeRow();
    const label = String(settings.label || "").trim() || "Reveal Spoilers";
    removeRow = phoenix.ui.addMessageAction({
      label,
      visible: (ctx) => hasSpoiler(ctx.message),
      onPress: (ctx) => revealMessage(ctx.message),
    });
  }

  addRow();
  syncDoubleClick();
  phoenix.ui.addMessageAction({
    label: "Reveal Spoilers in Chat",
    visible: (ctx) => !!phoenix.stores && !!channelFor(ctx),
    onPress: (ctx) => revealChat(channelFor(ctx)),
  });

  /// Older messages are uncovered as Discord loads them.
  phoenix.discord.onResponse({ method: "GET", pathSuffix: "/messages" }, (res) => {
    if (!settings.revealNew) return undefined;
    const list = res.json();
    if (!Array.isArray(list) || !list.some(hasSpoiler)) return undefined;
    return { body: JSON.stringify(list.map((message) => uncover(message) || message)) };
  });

  for (const event of [phoenix.gateway.messageCreate, phoenix.gateway.messageUpdate]) {
    if (event) {
      phoenix.hook(event, {
        before: (message) => (settings.revealNew ? uncover(message) : undefined),
      });
    }
  }
})();
