// @description Reveals every spoiler in a message from its menu, or in the whole chat, and can reveal every spoiler by itself. Only this device changes.
// @version 0.2.0
// @author DavidHiFi
// @permissions gateway messages discord

// Ported from Vencord's RevealAllSpoilers. Vencord revealed every spoiler in a
// message on Ctrl-click; Phoenix gives plugins no click on a spoiler, so the
// reveal is a row on the message menu instead, with a second row for the whole
// chat where Vencord had Ctrl+Shift-click. The message is shown again on
// this device with the spoiler marks taken out of its text and its attachments.
// Nothing is sent to Discord, and reloading the channel brings the spoilers back.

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
      description: "Automatically reveal all spoilers. No spoilers at all when enabled. Reopen a chat that is already on screen.",
      default: false,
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
      onPress: (ctx) => {
        const shown = uncover(ctx.message);
        if (!shown) {
          phoenix.ui.toast("Reveal All Spoilers: no spoilers found in this message");
          return;
        }
        if (!phoenix.messages.updateLocal(shown)) phoenix.ui.toast("Reveal All Spoilers: this Discord build cannot redraw messages");
      },
    });
  }

  addRow();
  phoenix.ui.addMessageAction({
    label: "Reveal Spoilers in Chat",
    visible: (ctx) => hasSpoiler(ctx.message),
    onPress: (ctx) => revealChat(ctx.channelId || (ctx.message && ctx.message.channel_id)),
  });

  /// Older messages are uncovered as Discord loads them.
  phoenix.discord.onResponse({ method: "GET", pathSuffix: "/messages" }, (res) => {
    if (!settings.revealNew) return undefined;
    const list = res.json();
    if (!Array.isArray(list) || !list.some(hasSpoiler)) return undefined;
    return { body: JSON.stringify(list.map((message) => uncover(message) || message)) };
  });

  const created = phoenix.gateway.messageCreate;
  if (created) {
    phoenix.hook(created, {
      before: (message) => (settings.revealNew ? uncover(message) : undefined),
    });
  }
})();
