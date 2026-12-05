(() => {
	"use strict";

	const TAG = "[HDI]";
	const BRIDGE_URL = "http://127.0.0.1:18791";
	const SLOT_COUNT = 12;
	const POLL_INTERVAL_SEC = 0.1;
	const HEARTBEAT_INTERVAL_SEC = 0.25;
	const INERT_CHECK_INTERVAL_SEC = 1.0;
	const SLOT_STALE_MS = 180;

	const HIGHLIGHT_LAYOUT = "file://{resources}/layout/custom/hdi_highlight.xml";
	const HIGHLIGHT_OVERLAY_ID = "HdiHighlightOverlay";
	const HIGHLIGHT_COLOR = "#FF5A00";
	const FADE_OUT_DURATION = "0.35s";
	const FADE_OUT_SEC = 0.35;
	const SOULS_ARM_DELAY_SEC = 0.03;
	const SOULS_TEXT_WASH_ACTIVE = "#FFFFFF";
	const SOULS_TEXT_SHADOW_ACTIVE = "0px 1px 3px 2.0 #000000cc";

	// Strict Spectator / replay HUD root classes. Active play remains 100% inert.
	const SPECTATOR_CLASSES = ["spec_mode", "TeamSpectator", "replay_playback"];
	const NON_SPECTATOR_CLASSES = [
		"connectedToHideout",
		"connectedToHeroTesting",
		"connectedToTutorial",
	];

	let spectatorActive = false;
	let handlerRegistered = false;
	let heartbeatScheduled = false;
	let slotSeq = 0;
	let heartbeatSeq = 0;
	let heartbeatImg = null;

	const slotImages = new Array(SLOT_COUNT).fill(null);
	const cachedCards = new Array(SLOT_COUNT).fill(null);
	const cachedRings = new Array(SLOT_COUNT).fill(null);
	const cachedSouls = new Array(SLOT_COUNT).fill(null);
	const cachedSoulsLabels = new Array(SLOT_COUNT).fill(null);
	const slotLastLoadedMs = new Array(SLOT_COUNT).fill(0);
	const slotActive = new Array(SLOT_COUNT).fill(false);
	const slotStateGen = new Array(SLOT_COUNT).fill(0);

	function log(msg) {
		try {
			$.Msg(TAG + " " + msg);
		} catch (e) {}
	}

	function isValid(panel) {
		try {
			return !!(panel && panel.IsValid());
		} catch (e) {
			return false;
		}
	}

	function getHudRoot() {
		let panel = $.GetContextPanel();
		let topMost = panel;
		while (isValid(panel)) {
			try {
				if (panel.id === "Hud") {
					return panel;
				}
			} catch (e) {}
			topMost = panel;
			panel = panel.GetParent();
		}
		if (isValid(topMost)) {
			try {
				const hud = topMost.FindChildTraverse("Hud");
				if (isValid(hud)) {
					return hud;
				}
			} catch (e) {}
		}
		return topMost;
	}

	function anyAncestorHasClass(startPanel, classNames) {
		let panel = startPanel;
		while (isValid(panel)) {
			for (let i = 0; i < classNames.length; i += 1) {
				try {
					if (panel.BHasClass(classNames[i])) {
						return true;
					}
				} catch (e) {}
			}
			panel = panel.GetParent();
		}
		return false;
	}

	function isSpectating(root) {
		const ctx = $.GetContextPanel();
		const start = isValid(ctx) ? ctx : root;
		if (!isValid(start)) {
			return false;
		}
		if (anyAncestorHasClass(start, NON_SPECTATOR_CLASSES)) {
			return false;
		}
		return anyAncestorHasClass(start, SPECTATOR_CLASSES);
	}

	function isCardDead(card) {
		if (!isValid(card)) {
			return false;
		}
		try {
			return !!card.BHasClass("Dead");
		} catch (e) {
			return false;
		}
	}

	function ensureHiddenImage(ctx, panelId) {
		let img = ctx.FindChildTraverse(panelId);
		if (!isValid(img)) {
			img = $.CreatePanel("Image", ctx, panelId);
			if (isValid(img)) {
				img.visible = false;
				img.hittest = false;
				img.style.width = "2px";
				img.style.height = "2px";
			}
		}
		return img;
	}

	function ensureImagePool() {
		const ctx = $.GetContextPanel();
		if (!isValid(ctx)) {
			return false;
		}

		if (!isValid(heartbeatImg)) {
			heartbeatImg = ensureHiddenImage(ctx, "HdiHeartbeatImg");
		}

		for (let i = 0; i < SLOT_COUNT; i += 1) {
			if (!isValid(slotImages[i])) {
				slotImages[i] = ensureHiddenImage(ctx, "HdiSlotImg_" + i);
			}
		}

		if (!handlerRegistered) {
			handlerRegistered = true;
			$.RegisterForUnhandledEvent("ImageLoaded", function (panel) {
				if (!spectatorActive) {
					return;
				}
				let pid = "";
				try {
					pid = panel ? String(panel.id) : "";
				} catch (e) {}
				if (pid.indexOf("HdiSlotImg_") !== 0) {
					return;
				}
				const idx = parseInt(pid.slice(11), 10);
				if (isNaN(idx) || idx < 0 || idx >= SLOT_COUNT) {
					return;
				}
				const card = cachedCards[idx];
				if (!isValid(card) || isCardDead(card)) {
					slotLastLoadedMs[idx] = 0;
					applySlotHighlight(idx, false, true);
					return;
				}
				slotLastLoadedMs[idx] = Date.now();
				applySlotHighlight(idx, true, false);
			});
		}

		return true;
	}

	function collectTopBarCards(root) {
		const topBar = root.FindChildTraverse("TopBar");
		if (!isValid(topBar)) {
			return [];
		}
		const cards = [];
		const teamIds = ["TeamFriendly", "TeamEnemy"];
		for (let t = 0; t < teamIds.length; t += 1) {
			const teamPanel = topBar.FindChildTraverse(teamIds[t]);
			if (!isValid(teamPanel)) {
				continue;
			}
			const container = teamPanel.FindChildTraverse("PlayersContainer");
			if (!isValid(container)) {
				continue;
			}
			const count = container.GetChildCount();
			for (let c = 0; c < count && cards.length < SLOT_COUNT; c += 1) {
				const child = container.GetChild(c);
				if (isValid(child)) {
					cards.push(child);
				}
			}
		}
		return cards;
	}

	function findSoulsContainer(card) {
		try {
			const matches = card.FindChildrenWithClassTraverse("SoulsValueContainer");
			if (matches && matches.length > 0 && isValid(matches[0])) {
				return matches[0];
			}
		} catch (e) {}
		return null;
	}

	function findSoulsLabel(soulsContainer) {
		if (!isValid(soulsContainer)) {
			return null;
		}
		try {
			const lbl = soulsContainer.FindChildTraverse("SoulsValue");
			if (isValid(lbl)) {
				return lbl;
			}
		} catch (e) {}
		return null;
	}

	function setRingState(ring, active, instantClear) {
		if (!isValid(ring)) {
			return;
		}
		try {
			if (active) {
				ring.SetHasClass("HdiInstantClear", false);
				ring.SetHasClass("HdiFadeOut", false);
				ring.SetHasClass("HdiActive", true);
			} else if (instantClear) {
				ring.SetHasClass("HdiActive", false);
				ring.SetHasClass("HdiFadeOut", false);
				ring.SetHasClass("HdiInstantClear", true);
			} else {
				ring.SetHasClass("HdiActive", false);
				ring.SetHasClass("HdiInstantClear", false);
				ring.SetHasClass("HdiFadeOut", true);
			}
		} catch (e) {}
	}

	function setSoulsBoxState(idx, souls, soulsLabel, active, instantClear) {
		const gen = idx >= 0 ? (slotStateGen[idx] += 1) : 0;
		if (isValid(souls)) {
			try {
				souls.style.transitionProperty = "background-color";
				souls.style.transitionTimingFunction = "ease-out";
				if (active) {
					souls.style.transitionDuration = "0.0s";
					souls.style.backgroundColor = HIGHLIGHT_COLOR;
					if (idx >= 0) {
						$.Schedule(SOULS_ARM_DELAY_SEC, function () {
							if (slotStateGen[idx] === gen && slotActive[idx] && isValid(souls)) {
								try {
									souls.style.transitionDuration = FADE_OUT_DURATION;
								} catch (e) {}
							}
						});
					}
				} else if (instantClear) {
					souls.style.transitionDuration = "0.0s";
					souls.style.backgroundColor = null;
				} else {
					souls.style.transitionDuration = FADE_OUT_DURATION;
					souls.style.backgroundColor = null;
				}
			} catch (e) {}
		}
		if (isValid(soulsLabel)) {
			try {
				if (active) {
					soulsLabel.style.washColor = SOULS_TEXT_WASH_ACTIVE;
					soulsLabel.style.textShadow = SOULS_TEXT_SHADOW_ACTIVE;
				} else if (instantClear || idx < 0) {
					soulsLabel.style.washColor = null;
					soulsLabel.style.textShadow = null;
				} else {
					$.Schedule(FADE_OUT_SEC, function () {
						if (slotStateGen[idx] === gen && !slotActive[idx] && isValid(soulsLabel)) {
							try {
								soulsLabel.style.washColor = null;
								soulsLabel.style.textShadow = null;
							} catch (e) {}
						}
					});
				}
			} catch (e) {}
		}
	}

	function clearDetachedSlotVisuals(card, ring, souls, soulsLabel) {
		if (isValid(card)) {
			try {
				card.SetHasClass("HdiActive", false);
			} catch (e) {}
		}
		setRingState(ring, false, true);
		setSoulsBoxState(-1, souls, soulsLabel, false, true);
	}

	function applySlotHighlight(idx, active, instantClear) {
		const card = cachedCards[idx];
		const ring = cachedRings[idx];
		const souls = cachedSouls[idx];
		const soulsLabel = cachedSoulsLabels[idx];

		if (slotActive[idx] === active && !instantClear) {
			return;
		}
		slotActive[idx] = active;

		if (isValid(card)) {
			try {
				card.SetHasClass("HdiActive", active);
			} catch (e) {}
		}
		setRingState(ring, active, instantClear);
		setSoulsBoxState(idx, souls, soulsLabel, active, instantClear);
	}

	function ensureCardOverlay(idx, card) {
		const prevCard = cachedCards[idx];
		if (prevCard !== card) {
			if (isValid(prevCard)) {
				clearDetachedSlotVisuals(
					prevCard,
					cachedRings[idx],
					cachedSouls[idx],
					cachedSoulsLabels[idx]
				);
			}
			cachedCards[idx] = card;
			cachedRings[idx] = null;
			cachedSouls[idx] = null;
			cachedSoulsLabels[idx] = null;
			slotActive[idx] = false;
			slotLastLoadedMs[idx] = 0;
		}

		if (!isValid(cachedSouls[idx])) {
			cachedSouls[idx] = findSoulsContainer(card);
			cachedSoulsLabels[idx] = findSoulsLabel(cachedSouls[idx]);
		}

		let ring = cachedRings[idx];
		if (!isValid(ring)) {
			const area = card.FindChildTraverse("HeroImageArea");
			if (isValid(area)) {
				ring = area.FindChildTraverse(HIGHLIGHT_OVERLAY_ID);
				if (!isValid(ring)) {
					ring = $.CreatePanel("Panel", area, HIGHLIGHT_OVERLAY_ID);
					if (isValid(ring)) {
						ring.hittest = false;
						ring.hittestchildren = false;
						ring.BLoadLayout(HIGHLIGHT_LAYOUT, false, false);
						ring.style.width = "100%";
						ring.style.height = "100%";
						ring.style.zIndex = "50";
					}
				}
				cachedRings[idx] = ring;
			}
		}
	}

	function clearSlot(idx, instantClear) {
		slotLastLoadedMs[idx] = 0;
		applySlotHighlight(idx, false, instantClear);
		cachedCards[idx] = null;
		cachedRings[idx] = null;
		cachedSouls[idx] = null;
		cachedSoulsLabels[idx] = null;
	}

	function resetAllHighlights() {
		for (let i = 0; i < SLOT_COUNT; i += 1) {
			clearSlot(i, true);
		}
	}

	function readClock(root) {
		try {
			const lbl = root.FindChildTraverse("GameTime");
			if (isValid(lbl) && lbl.text) {
				return String(lbl.text).trim();
			}
		} catch (e) {}
		return "";
	}

	function readCardHeroName(card) {
		try {
			const matches = card.FindChildrenWithClassTraverse("HeroName");
			if (matches && matches.length > 0 && isValid(matches[0]) && matches[0].text) {
				return String(matches[0].text).trim();
			}
		} catch (e) {}
		return "";
	}

	function heartbeatTick() {
		heartbeatScheduled = false;
		if (!spectatorActive) {
			return;
		}
		try {
			const root = getHudRoot();
			if (!isSpectating(root)) {
				return;
			}
			if (ensureImagePool() && isValid(heartbeatImg)) {
				const cards = collectTopBarCards(root);
				const count = Math.min(cards.length, SLOT_COUNT);
				const heroNames = [];
				let deadMask = 0;

				for (let i = 0; i < count; i += 1) {
					heroNames.push(readCardHeroName(cards[i]));
					if (isCardDead(cards[i])) {
						deadMask |= 1 << i;
					}
				}

				heartbeatSeq += 1;
				const clock = encodeURIComponent(readClock(root));
				const heroes = heroNames.map(encodeURIComponent).join(",");
				heartbeatImg.SetImage(
					BRIDGE_URL +
						"/heartbeat?clock=" +
						clock +
						"&slots=" +
						count +
						"&heroes=" +
						heroes +
						"&dead=" +
						deadMask +
						"&t=" +
						heartbeatSeq
				);
			}
		} catch (e) {}

		if (spectatorActive) {
			heartbeatScheduled = true;
			$.Schedule(HEARTBEAT_INTERVAL_SEC, heartbeatTick);
		}
	}

	function pollTick() {
		let nextDelay = INERT_CHECK_INTERVAL_SEC;
		try {
			const root = getHudRoot();
			if (isSpectating(root)) {
				if (!spectatorActive) {
					spectatorActive = true;
					log("Spectator/replay mode active; bridge polling enabled.");
				}
				if (ensureImagePool()) {
					if (!heartbeatScheduled) {
						heartbeatScheduled = true;
						$.Schedule(0.05, heartbeatTick);
					}

					const cards = collectTopBarCards(root);
					const count = Math.min(cards.length, SLOT_COUNT);
					const now = Date.now();

					for (let i = 0; i < count; i += 1) {
						const card = cards[i];
						ensureCardOverlay(i, card);

						if (isCardDead(card)) {
							slotLastLoadedMs[i] = 0;
							applySlotHighlight(i, false, true);
						} else if (slotActive[i] && now - slotLastLoadedMs[i] > SLOT_STALE_MS) {
							applySlotHighlight(i, false, false);
						}
					}

					for (let i = count; i < SLOT_COUNT; i += 1) {
						if (cachedCards[i] !== null || slotActive[i]) {
							clearSlot(i, true);
						}
					}

					slotSeq += 1;
					for (let i = 0; i < count; i += 1) {
						if (isValid(slotImages[i])) {
							slotImages[i].SetImage(BRIDGE_URL + "/slot/" + i + "?t=" + slotSeq);
						}
					}
				}
				nextDelay = POLL_INTERVAL_SEC;
			} else if (spectatorActive) {
				spectatorActive = false;
				resetAllHighlights();
				log("Left spectator/replay mode; bridge polling paused.");
			}
		} catch (e) {}

		$.Schedule(nextDelay, pollTick);
	}

	log("Loaded hdi_bridge.js (waiting for spectator/replay mode).");
	$.Schedule(INERT_CHECK_INTERVAL_SEC, pollTick);
})();
