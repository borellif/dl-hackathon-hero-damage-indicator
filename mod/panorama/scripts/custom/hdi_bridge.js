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
	const SETTINGS_LAYOUT = "file://{resources}/layout/custom/hdi_settings.xml";
	const HIGHLIGHT_OVERLAY_ID = "HdiHighlightOverlay";

	const DEFAULT_HIGHLIGHT_COLOR = "#FF5A00";
	const DEFAULT_ALPHA_PCT = 100;
	const DEFAULT_HOLD_MS = 650;
	const DEFAULT_FADE_MS = 350;
	const DEFAULT_SHAPE = "wedge";
	const DEFAULT_MIN_DAMAGE = 1;
	const DEFAULT_HUE = 21.176;
	const DEFAULT_SAT = 1.0;
	const DEFAULT_VAL = 1.0;

	const MIN_VAL_PCT = 25;
	const MAX_VAL_PCT = 100;
	const MIN_ALPHA_PCT = 0;
	const MAX_ALPHA_PCT = 100;
	const MIN_HOLD_MS = 100;
	const MAX_HOLD_MS = 3000;
	const MIN_FADE_MS = 0;
	const MAX_FADE_MS = 1500;
	const MIN_DAMAGE_THRESHOLD = 1;
	const MAX_DAMAGE_THRESHOLD = 100;

	const FADE_OUT_DURATION = "0.35s";
	const SOULS_ARM_DELAY_SEC = 0.03;
	const SOULS_TEXT_WASH_ACTIVE = "#FFFFFF";
	const SOULS_TEXT_SHADOW_ACTIVE = "0px 1px 3px 2.0 #000000cc";

	// Strict Spectator / replay HUD root classes. Active play remains 100% inert.
	const SPECTATOR_CLASSES = ["spec_mode", "TeamSpectator", "replay_playback"];
	const STAGING_SETTINGS_CLASSES = ["connectedToHideout", "connectedToHeroTesting"];
	const NON_SPECTATOR_CLASSES = [
		"connectedToHideout",
		"connectedToHeroTesting",
		"connectedToTutorial",
	];

	const settings = {
		hue: DEFAULT_HUE,
		sat: DEFAULT_SAT,
		val: DEFAULT_VAL,
		color: DEFAULT_HIGHLIGHT_COLOR,
		alphaPct: DEFAULT_ALPHA_PCT,
		holdMs: DEFAULT_HOLD_MS,
		fadeMs: DEFAULT_FADE_MS,
		shape: DEFAULT_SHAPE,
		minDamage: DEFAULT_MIN_DAMAGE,
	};

	let spectatorActive = false;
	let settingsAllowedActive = false;
	let handlerRegistered = false;
	let heartbeatScheduled = false;
	let slotSeq = 0;
	let heartbeatSeq = 0;
	let settingsSeq = 0;
	let hydrateSeq = 0;
	let settingsHydrated = false;
	let settingsHydrateInFlight = false;
	let userModifiedSettings = false;
	let lastSettingsUiProbeMs = 0;
	let heartbeatImg = null;
	let settingsImg = null;
	let syncRgImg = null;
	let syncBaImg = null;
	let syncTimingImg = null;
	let syncFilterImg = null;
	const hydratedParts = {
		r: null,
		g: null,
		b: null,
		alpha: null,
		shape: null,
		holdMs: null,
		fadeMs: null,
		minDamage: null,
	};

	let settingsUiInitialized = false;
	let settingsModalOpen = false;
	let suppressHexInputEvent = false;
	let previewAnimGen = 0;
	let escMenuPanel = null;
	let toggleBtnPanel = null;
	let toggleSwatchPanel = null;
	let settingsHostPanel = null;
	let settingsBackdropPanel = null;
	let settingsModalPanel = null;
	let wheelCursorPanel = null;
	let previewRingPanel = null;
	let previewWedgePanel = null;
	let previewSoulsPanel = null;
	let hexSwatchPanel = null;
	let hexInputPanel = null;
	let hexAlphaBadgeLabel = null;
	let shapeReadoutLabel = null;
	let shapeCircleBtn = null;
	let shapeWedgeBtn = null;
	let valueReadoutLabel = null;
	let alphaReadoutLabel = null;
	let holdReadoutLabel = null;
	let fadeReadoutLabel = null;
	let minDamageReadoutLabel = null;

	const wheelNodes = [];
	const valueSegments = [];
	const alphaSegments = [];
	const holdSegments = [];
	const fadeSegments = [];
	const minDamageSegments = [];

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

	function clamp(val, min, max) {
		if (val < min) {
			return min;
		}
		if (val > max) {
			return max;
		}
		return val;
	}

	function byteToHex(n) {
		const clamped = clamp(Math.round(n), 0, 255);
		const hex = clamped.toString(16).toUpperCase();
		return hex.length === 1 ? "0" + hex : hex;
	}

	function hsvToHex(h, s, v) {
		const hue = ((h % 360) + 360) % 360;
		const sat = clamp(s, 0, 1);
		const val = clamp(v, 0, 1);
		const c = val * sat;
		const x = c * (1 - Math.abs(((hue / 60) % 2) - 1));
		const m = val - c;
		let r = 0;
		let g = 0;
		let b = 0;

		if (hue < 60) {
			r = c;
			g = x;
		} else if (hue < 120) {
			r = x;
			g = c;
		} else if (hue < 180) {
			g = c;
			b = x;
		} else if (hue < 240) {
			g = x;
			b = c;
		} else if (hue < 300) {
			r = x;
			b = c;
		} else {
			r = c;
			b = x;
		}

		return (
			"#" +
			byteToHex((r + m) * 255) +
			byteToHex((g + m) * 255) +
			byteToHex((b + m) * 255)
		);
	}

	function rgbToHsv(rByte, gByte, bByte) {
		const r = clamp(rByte, 0, 255) / 255.0;
		const g = clamp(gByte, 0, 255) / 255.0;
		const b = clamp(bByte, 0, 255) / 255.0;
		const max = Math.max(r, g, b);
		const min = Math.min(r, g, b);
		const d = max - min;
		let h = 0;
		if (d > 0) {
			if (max === r) {
				h = 60.0 * (((g - b) / d) % 6);
			} else if (max === g) {
				h = 60.0 * ((b - r) / d + 2);
			} else {
				h = 60.0 * ((r - g) / d + 4);
			}
		}
		if (h < 0) {
			h += 360.0;
		}
		const s = max === 0 ? 0 : d / max;
		return { h: h, s: s, v: max };
	}

	function parseHexColor(raw) {
		if (!raw) {
			return null;
		}
		const trimmed = String(raw).trim();
		const hex = trimmed.charAt(0) === "#" ? trimmed.slice(1) : trimmed;
		if (!/^[0-9a-fA-F]{6}$/.test(hex)) {
			return null;
		}
		const upper = hex.toUpperCase();
		return {
			hex: "#" + upper,
			r: parseInt(upper.slice(0, 2), 16),
			g: parseInt(upper.slice(2, 4), 16),
			b: parseInt(upper.slice(4, 6), 16),
		};
	}

	function colorWithAlphaPct(rgbHex, alphaPct) {
		const alphaByte = Math.round((clamp(alphaPct, 0, 100) / 100) * 255);
		return rgbHex + byteToHex(alphaByte);
	}

	function currentBorderColor() {
		return colorWithAlphaPct(settings.color, settings.alphaPct);
	}

	function currentFillColor() {
		const fillPct = Math.round(settings.alphaPct * 0.25);
		return colorWithAlphaPct(settings.color, fillPct);
	}

	function currentFadeSec() {
		return clamp(settings.fadeMs, MIN_FADE_MS, MAX_FADE_MS) / 1000.0;
	}

	function currentFadeCss() {
		return currentFadeSec().toFixed(2) + "s";
	}

	function getTopMostRoot() {
		let panel = $.GetContextPanel();
		let topMost = panel;
		while (isValid(panel)) {
			topMost = panel;
			panel = panel.GetParent();
		}
		return topMost;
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

	function findEscapeMenuRootFromChild(child) {
		let panel = child;
		let fallback = child;
		while (isValid(panel)) {
			try {
				if (isValid(panel.FindChild("EscapeBackground"))) {
					return panel;
				}
				if (panel.BHasClass("ShowEscapeMenu")) {
					return panel;
				}
				const parent = panel.GetParent();
				if (isValid(parent) && (parent.id === "Hud" || !isValid(parent.GetParent()))) {
					return panel;
				}
			} catch (e) {}
			fallback = panel;
			panel = panel.GetParent();
		}
		return fallback;
	}

	function findEscapeMenu() {
		if (isValid(escMenuPanel)) {
			return escMenuPanel;
		}
		const topMost = getTopMostRoot();
		if (!isValid(topMost)) {
			return null;
		}
		try {
			const escBg = topMost.FindChildTraverse("EscapeBackground");
			if (isValid(escBg) && isValid(escBg.GetParent())) {
				escMenuPanel = escBg.GetParent();
				return escMenuPanel;
			}
		} catch (e) {}
		try {
			const pf = topMost.FindChildTraverse("PlayerFeedback");
			if (isValid(pf)) {
				escMenuPanel = findEscapeMenuRootFromChild(pf);
				return escMenuPanel;
			}
		} catch (e) {}
		try {
			const rows = topMost.FindChildrenWithClassTraverse("FeedbackRow");
			if (rows && rows.length > 0 && isValid(rows[0])) {
				escMenuPanel = findEscapeMenuRootFromChild(rows[0]);
				return escMenuPanel;
			}
		} catch (e) {}
		try {
			const sRows = topMost.FindChildrenWithClassTraverse("SettingsRow");
			if (sRows && sRows.length > 0 && isValid(sRows[0])) {
				escMenuPanel = findEscapeMenuRootFromChild(sRows[0]);
				return escMenuPanel;
			}
		} catch (e) {}
		return null;
	}

	function isEscapeMenuShowing() {
		const esc = findEscapeMenu();
		if (!isValid(esc)) {
			return false;
		}
		try {
			return !!esc.BHasClass("ShowEscapeMenu");
		} catch (e) {
			return false;
		}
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

	function isStagingSettingsAllowed(root) {
		const ctx = $.GetContextPanel();
		const start = isValid(ctx) ? ctx : root;
		if (!isValid(start)) {
			return false;
		}
		return anyAncestorHasClass(start, STAGING_SETTINGS_CLASSES);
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

	function ensureSyncImage(ctx, panelId) {
		let img = ctx.FindChildTraverse(panelId);
		if (!isValid(img)) {
			img = $.CreatePanel("Image", ctx, panelId);
			if (isValid(img)) {
				img.visible = true;
				img.hittest = false;
				img.style.opacity = "0.0";
				img.style.position = "-9999px -9999px 0px";
			}
		}
		return img;
	}

	function decodeSyncDimension(actualPx, uiScale) {
		const scale = uiScale && uiScale > 0.01 ? uiScale : 1.0;
		const unscaled = Math.round(actualPx / scale);
		if (unscaled < 2) {
			return null;
		}
		return Math.round(unscaled / 2) - 1;
	}

	function tryApplyHydratedSettings() {
		if (
			userModifiedSettings ||
			hydratedParts.r === null ||
			hydratedParts.g === null ||
			hydratedParts.b === null ||
			hydratedParts.alpha === null ||
			hydratedParts.holdMs === null ||
			hydratedParts.fadeMs === null ||
			hydratedParts.minDamage === null
		) {
			return;
		}
		settingsHydrated = true;
		settingsHydrateInFlight = false;

		const r = clamp(hydratedParts.r, 0, 255);
		const g = clamp(hydratedParts.g, 0, 255);
		const b = clamp(hydratedParts.b, 0, 255);
		const hsv = rgbToHsv(r, g, b);
		settings.hue = hsv.h;
		settings.sat = hsv.s;
		settings.val = clamp(hsv.v, MIN_VAL_PCT / 100.0, MAX_VAL_PCT / 100.0);
		settings.color = "#" + byteToHex(r) + byteToHex(g) + byteToHex(b);
		settings.alphaPct = clamp(hydratedParts.alpha, MIN_ALPHA_PCT, MAX_ALPHA_PCT);
		settings.shape = hydratedParts.shape === "wedge" ? "wedge" : "circle";
		settings.holdMs = clamp(hydratedParts.holdMs, MIN_HOLD_MS, MAX_HOLD_MS);
		settings.fadeMs = clamp(hydratedParts.fadeMs, MIN_FADE_MS, MAX_FADE_MS);
		settings.minDamage = clamp(
			Math.round(hydratedParts.minDamage),
			MIN_DAMAGE_THRESHOLD,
			MAX_DAMAGE_THRESHOLD
		);

		applySettingsToAllCachedPanels();
		updateSettingsUiVisuals();
		log(
			"Hydrated persisted settings from helper (" +
				settings.color +
				", " +
				settings.alphaPct +
				"%, " +
				settings.holdMs +
				"ms hold, " +
				settings.fadeMs +
				"ms fade, " +
				settings.shape +
				", " +
				settings.minDamage +
				"HP min)."
		);
	}

	function hydrateSettingsFromHelper() {
		if (
			settingsHydrated ||
			settingsHydrateInFlight ||
			userModifiedSettings ||
			!settingsAllowedActive
		) {
			return;
		}
		if (!ensureImagePool()) {
			return;
		}
		if (
			!isValid(syncRgImg) ||
			!isValid(syncBaImg) ||
			!isValid(syncTimingImg) ||
			!isValid(syncFilterImg)
		) {
			return;
		}
		settingsHydrateInFlight = true;
		hydrateSeq += 1;
		try {
			syncRgImg.SetImage(BRIDGE_URL + "/settings/rg?t=" + hydrateSeq);
			syncBaImg.SetImage(BRIDGE_URL + "/settings/ba?t=" + hydrateSeq);
			syncTimingImg.SetImage(BRIDGE_URL + "/settings/timing?t=" + hydrateSeq);
			syncFilterImg.SetImage(BRIDGE_URL + "/settings/filter?t=" + hydrateSeq);
		} catch (e) {
			settingsHydrateInFlight = false;
		}
	}

	function ensureImagePool() {
		const ctx = $.GetContextPanel();
		if (!isValid(ctx)) {
			return false;
		}

		if (!isValid(heartbeatImg)) {
			heartbeatImg = ensureHiddenImage(ctx, "HdiHeartbeatImg");
		}

		if (!isValid(settingsImg)) {
			settingsImg = ensureHiddenImage(ctx, "HdiSettingsImg");
		}

		if (!isValid(syncRgImg)) {
			syncRgImg = ensureSyncImage(ctx, "HdiSyncRgImg");
		}
		if (!isValid(syncBaImg)) {
			syncBaImg = ensureSyncImage(ctx, "HdiSyncBaImg");
		}
		if (!isValid(syncTimingImg)) {
			syncTimingImg = ensureSyncImage(ctx, "HdiSyncTimingImg");
		}
		if (!isValid(syncFilterImg)) {
			syncFilterImg = ensureSyncImage(ctx, "HdiSyncFilterImg");
		}

		for (let i = 0; i < SLOT_COUNT; i += 1) {
			if (!isValid(slotImages[i])) {
				slotImages[i] = ensureHiddenImage(ctx, "HdiSlotImg_" + i);
			}
		}

		if (!handlerRegistered) {
			handlerRegistered = true;
			$.RegisterForUnhandledEvent("ImageLoaded", function (panel) {
				if (!spectatorActive && !settingsAllowedActive) {
					return;
				}
				let pid = "";
				try {
					pid = panel ? String(panel.id) : "";
				} catch (e) {}

				if (pid === "HdiHeartbeatImg") {
					if (!settingsHydrated && !settingsHydrateInFlight && !userModifiedSettings) {
						hydrateSettingsFromHelper();
					}
					return;
				}

				if (
					pid === "HdiSyncRgImg" ||
					pid === "HdiSyncBaImg" ||
					pid === "HdiSyncTimingImg" ||
					pid === "HdiSyncFilterImg"
				) {
					const targetPanel = panel;
					$.Schedule(0.05, function () {
						if (!isValid(targetPanel) || userModifiedSettings) {
							return;
						}
						try {
							const wVal = decodeSyncDimension(
								targetPanel.actuallayoutwidth,
								targetPanel.actualuiscale_x
							);
							const hVal = decodeSyncDimension(
								targetPanel.actuallayoutheight,
								targetPanel.actualuiscale_y
							);
							if (wVal === null || hVal === null) {
								return;
							}
							if (pid === "HdiSyncRgImg") {
								hydratedParts.r = wVal;
								hydratedParts.g = hVal;
							} else if (pid === "HdiSyncBaImg") {
								hydratedParts.b = wVal;
								if (hVal >= 128) {
									hydratedParts.shape = "wedge";
									hydratedParts.alpha = hVal - 128;
								} else {
									hydratedParts.shape = "circle";
									hydratedParts.alpha = hVal;
								}
							} else if (pid === "HdiSyncTimingImg") {
								hydratedParts.holdMs = wVal * 10;
								hydratedParts.fadeMs = hVal * 10;
							} else if (pid === "HdiSyncFilterImg") {
								hydratedParts.minDamage = wVal;
							}
							tryApplyHydratedSettings();
						} catch (e) {}
					});
					return;
				}

				if (!spectatorActive || pid.indexOf("HdiSlotImg_") !== 0) {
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

	function syncSettingsToHelper(isReset) {
		if (!settingsAllowedActive) {
			return;
		}
		if (!ensureImagePool() || !isValid(settingsImg)) {
			return;
		}
		try {
			settingsSeq += 1;
			const hexBare = settings.color.replace("#", "");
			let url =
				BRIDGE_URL +
				"/settings?color=" +
				encodeURIComponent(hexBare) +
				"&alpha=" +
				Math.round(settings.alphaPct) +
				"&hold_ms=" +
				Math.round(settings.holdMs) +
				"&fade_ms=" +
				Math.round(settings.fadeMs) +
				"&shape=" +
				encodeURIComponent(settings.shape) +
				"&min_damage=" +
				Math.round(settings.minDamage);
			if (isReset) {
				url += "&reset=1";
			}
			url += "&t=" + settingsSeq;
			settingsImg.SetImage(url);
		} catch (e) {}
	}

	function positionRingBehindPortrait(ring) {
		if (!isValid(ring)) {
			return;
		}
		try {
			const area = ring.GetParent();
			if (!isValid(area)) {
				return;
			}
			ring.style.zIndex = "0";
			const coinBgs = area.FindChildrenWithClassTraverse("HeroContentsCoinBackground");
			if (coinBgs && coinBgs.length > 0 && isValid(coinBgs[0]) && coinBgs[0].GetParent() === area) {
				area.MoveChildAfter(ring, coinBgs[0]);
				return;
			}
			const heroBadge = area.FindChildTraverse("HeroBadge");
			if (isValid(heroBadge) && heroBadge.GetParent() === area) {
				area.MoveChildBefore(ring, heroBadge);
				return;
			}
			const firstChild = area.GetChild(0);
			if (isValid(firstChild) && firstChild !== ring) {
				area.MoveChildAfter(ring, firstChild);
			}
		} catch (e) {}
	}

	function styleRingPanel(ring) {
		if (!isValid(ring)) {
			return;
		}
		try {
			const isWedge = settings.shape === "wedge";
			const borderCol = currentBorderColor();
			const fillCol = currentFillColor();
			ring.SetHasClass("HdiShapeWedge", isWedge);
			ring.SetHasClass("HdiShapeCircle", !isWedge);
			const inner = ring.FindChildTraverse("HdiPortraitRing");
			if (isValid(inner)) {
				inner.style.border = "3px solid " + borderCol;
				inner.style.backgroundColor = fillCol;
			}
			const wedge = ring.FindChildTraverse("HdiWedgeShape");
			if (isValid(wedge)) {
				wedge.style.border = "3px solid " + borderCol;
				wedge.style.borderTopWidth = "0px";
				wedge.style.backgroundColor = fillCol;
			}
		} catch (e) {}
	}

	function applySettingsToAllCachedPanels() {
		const borderCol = currentBorderColor();
		const fadeCss = currentFadeCss();
		for (let i = 0; i < SLOT_COUNT; i += 1) {
			if (isValid(cachedRings[i])) {
				styleRingPanel(cachedRings[i]);
			}
			if (slotActive[i] && isValid(cachedSouls[i])) {
				try {
					cachedSouls[i].style.backgroundColor = borderCol;
					cachedSouls[i].style.transitionDuration = fadeCss;
				} catch (e) {}
			}
		}
	}

	function updateSettingsUiVisuals() {
		const borderCol = currentBorderColor();
		const fillCol = currentFillColor();

		if (isValid(toggleSwatchPanel)) {
			try {
				toggleSwatchPanel.style.backgroundColor = borderCol;
			} catch (e) {}
		}

		if (isValid(hexSwatchPanel)) {
			try {
				hexSwatchPanel.style.backgroundColor = borderCol;
			} catch (e) {}
		}

		if (isValid(hexInputPanel)) {
			try {
				const cur = String(hexInputPanel.text || "").trim().toUpperCase();
				if (cur !== settings.color) {
					suppressHexInputEvent = true;
					hexInputPanel.text = settings.color;
					suppressHexInputEvent = false;
				}
			} catch (e) {
				suppressHexInputEvent = false;
			}
		}

		if (isValid(hexAlphaBadgeLabel)) {
			try {
				hexAlphaBadgeLabel.text = Math.round(settings.alphaPct) + "%";
			} catch (e) {}
		}

		const isWedge = settings.shape === "wedge";
		if (isValid(shapeReadoutLabel)) {
			try {
				shapeReadoutLabel.text = isWedge ? "Spectate Wedge" : "Circle Ring";
			} catch (e) {}
		}
		if (isValid(shapeCircleBtn)) {
			try {
				shapeCircleBtn.SetHasClass("HdiShapeSelected", !isWedge);
			} catch (e) {}
		}
		if (isValid(shapeWedgeBtn)) {
			try {
				shapeWedgeBtn.SetHasClass("HdiShapeSelected", isWedge);
			} catch (e) {}
		}

		if (isValid(valueReadoutLabel)) {
			try {
				valueReadoutLabel.text = Math.round(settings.val * 100) + "%";
			} catch (e) {}
		}

		if (isValid(alphaReadoutLabel)) {
			try {
				alphaReadoutLabel.text = Math.round(settings.alphaPct) + "%";
			} catch (e) {}
		}

		if (isValid(holdReadoutLabel)) {
			try {
				holdReadoutLabel.text = Math.round(settings.holdMs) + " ms";
			} catch (e) {}
		}

		if (isValid(fadeReadoutLabel)) {
			try {
				fadeReadoutLabel.text = Math.round(settings.fadeMs) + " ms";
			} catch (e) {}
		}

		if (isValid(minDamageReadoutLabel)) {
			try {
				minDamageReadoutLabel.text = Math.round(settings.minDamage) + " HP";
			} catch (e) {}
		}

		if (isValid(previewRingPanel)) {
			try {
				previewRingPanel.visible = !isWedge;
				previewRingPanel.style.border = "3px solid " + borderCol;
				previewRingPanel.style.backgroundColor = fillCol;
			} catch (e) {}
		}

		if (isValid(previewWedgePanel)) {
			try {
				previewWedgePanel.visible = isWedge;
				previewWedgePanel.style.border = "3px solid " + borderCol;
				previewWedgePanel.style.borderTopWidth = "0px";
				previewWedgePanel.style.backgroundColor = fillCol;
			} catch (e) {}
		}

		if (isValid(previewSoulsPanel)) {
			try {
				previewSoulsPanel.style.backgroundColor = borderCol;
			} catch (e) {}
		}

		// Re-tint wheel nodes for current brightness (Value).
		for (let i = 0; i < wheelNodes.length; i += 1) {
			const node = wheelNodes[i];
			if (isValid(node.panel)) {
				try {
					node.panel.style.backgroundColor = hsvToHex(node.h, node.s, settings.val);
				} catch (e) {}
			}
		}

		// Position wheel cursor at polar coordinates (r = sat * 60, theta = hue).
		if (isValid(wheelCursorPanel)) {
			try {
				const wheelCenter = 80;
				const maxRadius = 60;
				const rad = (settings.hue * Math.PI) / 180.0;
				const cx = wheelCenter + Math.cos(rad) * settings.sat * maxRadius - 8;
				const cy = wheelCenter + Math.sin(rad) * settings.sat * maxRadius - 8;
				wheelCursorPanel.style.position = Math.round(cx) + "px " + Math.round(cy) + "px 0px";
			} catch (e) {}
		}

		// Update Brightness track segments.
		const valPct = Math.round(settings.val * 100);
		for (let i = 0; i < valueSegments.length; i += 1) {
			const seg = valueSegments[i];
			if (isValid(seg.panel)) {
				try {
					const segColor = hsvToHex(settings.hue, settings.sat, seg.value / 100.0);
					seg.panel.style.backgroundColor = segColor;
					seg.panel.style.border =
						Math.abs(seg.value - valPct) <= 3 ? "2px solid #FFFFFF" : "0px solid #00000000";
				} catch (e) {}
			}
		}

		// Update Opacity track segments.
		for (let i = 0; i < alphaSegments.length; i += 1) {
			const seg = alphaSegments[i];
			if (isValid(seg.panel)) {
				try {
					const active = seg.value <= settings.alphaPct;
					seg.panel.style.backgroundColor = active
						? colorWithAlphaPct(settings.color, Math.max(seg.value, 12))
						: "#222834";
				} catch (e) {}
			}
		}

		// Update Hold Time track segments.
		for (let i = 0; i < holdSegments.length; i += 1) {
			const seg = holdSegments[i];
			if (isValid(seg.panel)) {
				try {
					seg.panel.style.backgroundColor =
						seg.value <= settings.holdMs ? settings.color : "#222834";
				} catch (e) {}
			}
		}

		// Update Fade-Out Time track segments.
		for (let i = 0; i < fadeSegments.length; i += 1) {
			const seg = fadeSegments[i];
			if (isValid(seg.panel)) {
				try {
					seg.panel.style.backgroundColor =
						seg.value <= settings.fadeMs ? settings.color : "#222834";
				} catch (e) {}
			}
		}

		// Update Minimum Hero Damage track segments.
		for (let i = 0; i < minDamageSegments.length; i += 1) {
			const seg = minDamageSegments[i];
			if (isValid(seg.panel)) {
				try {
					seg.panel.style.backgroundColor =
						seg.value <= settings.minDamage ? settings.color : "#222834";
				} catch (e) {}
			}
		}
	}

	function commitSettings(isReset) {
		userModifiedSettings = true;
		settingsHydrated = true;
		applySettingsToAllCachedPanels();
		updateSettingsUiVisuals();
		syncSettingsToHelper(isReset);
	}

	function setColorFromHsv(h, s, v) {
		settings.hue = ((h % 360) + 360) % 360;
		settings.sat = clamp(s, 0, 1);
		settings.val = clamp(v, MIN_VAL_PCT / 100.0, MAX_VAL_PCT / 100.0);
		settings.color = hsvToHex(settings.hue, settings.sat, settings.val);
		commitSettings(false);
	}

	function setAlphaPct(alphaPct) {
		settings.alphaPct = clamp(Math.round(alphaPct), MIN_ALPHA_PCT, MAX_ALPHA_PCT);
		commitSettings(false);
	}

	function setHoldMs(holdMs) {
		settings.holdMs = clamp(Math.round(holdMs), MIN_HOLD_MS, MAX_HOLD_MS);
		commitSettings(false);
	}

	function setColorFromHex(raw) {
		const parsed = parseHexColor(raw);
		if (!parsed) {
			return false;
		}
		const hsv = rgbToHsv(parsed.r, parsed.g, parsed.b);
		settings.hue = hsv.h;
		settings.sat = hsv.s;
		settings.val = clamp(hsv.v, MIN_VAL_PCT / 100.0, MAX_VAL_PCT / 100.0);
		settings.color = parsed.hex;
		commitSettings(false);
		return true;
	}

	function setShape(shape) {
		settings.shape = shape === "wedge" ? "wedge" : "circle";
		commitSettings(false);
	}

	function setFadeMs(fadeMs) {
		settings.fadeMs = clamp(Math.round(fadeMs), MIN_FADE_MS, MAX_FADE_MS);
		commitSettings(false);
	}

	function setMinDamage(minDamage) {
		settings.minDamage = clamp(
			Math.round(minDamage),
			MIN_DAMAGE_THRESHOLD,
			MAX_DAMAGE_THRESHOLD
		);
		commitSettings(false);
	}

	function resetSettingsToDefaults() {
		settings.hue = DEFAULT_HUE;
		settings.sat = DEFAULT_SAT;
		settings.val = DEFAULT_VAL;
		settings.color = DEFAULT_HIGHLIGHT_COLOR;
		settings.alphaPct = DEFAULT_ALPHA_PCT;
		settings.holdMs = DEFAULT_HOLD_MS;
		settings.fadeMs = DEFAULT_FADE_MS;
		settings.shape = DEFAULT_SHAPE;
		settings.minDamage = DEFAULT_MIN_DAMAGE;
		commitSettings(true);
		log(
			"Reset highlight settings to defaults (#FF5A00, 100%, 650ms hold, 350ms fade, wedge, 1HP min)."
		);
	}

	function triggerPreviewCycle() {
		const activeVisual =
			settings.shape === "wedge" ? previewWedgePanel : previewRingPanel;
		if (!isValid(activeVisual) || !isValid(previewSoulsPanel)) {
			return;
		}
		previewAnimGen += 1;
		const gen = previewAnimGen;
		const borderCol = currentBorderColor();
		const fadeSec = currentFadeSec();
		const fadeCss = currentFadeCss();
		const holdSec = settings.holdMs / 1000.0;

		try {
			activeVisual.style.transitionDuration = "0.0s";
			activeVisual.style.opacity = "1.0";
			previewSoulsPanel.style.transitionDuration = "0.0s";
			previewSoulsPanel.style.backgroundColor = borderCol;
		} catch (e) {}

		$.Schedule(holdSec, function () {
			if (previewAnimGen !== gen || !isValid(activeVisual) || !isValid(previewSoulsPanel)) {
				return;
			}
			try {
				activeVisual.style.transitionDuration = fadeCss;
				activeVisual.style.opacity = "0.0";
				previewSoulsPanel.style.transitionDuration = fadeCss;
				previewSoulsPanel.style.backgroundColor = "#242B38";
			} catch (e) {}

			$.Schedule(fadeSec + 0.45, function () {
				if (previewAnimGen !== gen || !isValid(activeVisual) || !isValid(previewSoulsPanel)) {
					return;
				}
				try {
					activeVisual.style.transitionDuration = "0.15s";
					activeVisual.style.opacity = "1.0";
					previewSoulsPanel.style.transitionDuration = "0.15s";
					previewSoulsPanel.style.backgroundColor = currentBorderColor();
				} catch (e) {}
			});
		});
	}

	function buildColorWheel(wheelPanel) {
		wheelNodes.length = 0;
		const wheelCenter = 80;
		const rings = [
			{ radius: 60, count: 24, sat: 1.0, size: 17 },
			{ radius: 40, count: 18, sat: 0.68, size: 16 },
			{ radius: 20, count: 10, sat: 0.36, size: 15 },
		];

		for (let r = 0; r < rings.length; r += 1) {
			const spec = rings[r];
			for (let i = 0; i < spec.count; i += 1) {
				const h = (i * 360.0) / spec.count;
				const rad = (h * Math.PI) / 180.0;
				const x = Math.round(wheelCenter + Math.cos(rad) * spec.radius - spec.size / 2);
				const y = Math.round(wheelCenter + Math.sin(rad) * spec.radius - spec.size / 2);
				const cell = $.CreatePanel("Button", wheelPanel, "HdiWheelCell_" + r + "_" + i);
				if (isValid(cell)) {
					cell.AddClass("HdiWheelCell");
					cell.hittest = true;
					cell.style.width = spec.size + "px";
					cell.style.height = spec.size + "px";
					cell.style.position = x + "px " + y + "px 0px";
					cell.style.backgroundColor = hsvToHex(h, spec.sat, settings.val);
					cell.SetPanelEvent("onactivate", function () {
						setColorFromHsv(h, spec.sat, settings.val);
					});
					wheelNodes.push({ panel: cell, h: h, s: spec.sat });
				}
			}
		}

		// Center white / neutral node (Saturation = 0).
		const centerSize = 18;
		const centerCell = $.CreatePanel("Button", wheelPanel, "HdiWheelCell_Center");
		if (isValid(centerCell)) {
			centerCell.AddClass("HdiWheelCell");
			centerCell.hittest = true;
			centerCell.style.width = centerSize + "px";
			centerCell.style.height = centerSize + "px";
			centerCell.style.position =
				Math.round(wheelCenter - centerSize / 2) +
				"px " +
				Math.round(wheelCenter - centerSize / 2) +
				"px 0px";
			centerCell.style.backgroundColor = hsvToHex(0, 0, settings.val);
			centerCell.SetPanelEvent("onactivate", function () {
				setColorFromHsv(settings.hue, 0.0, settings.val);
			});
			wheelNodes.push({ panel: centerCell, h: 0, s: 0.0 });
		}

		// Keep cursor drawn above all color nodes.
		if (isValid(wheelCursorPanel)) {
			try {
				wheelPanel.MoveChildAfter(wheelCursorPanel, wheelPanel.GetChild(wheelPanel.GetChildCount() - 1));
			} catch (e) {}
		}
	}

	function buildSegmentedTrack(trackPanel, values, targetArray, onSelect) {
		targetArray.length = 0;
		if (!isValid(trackPanel)) {
			return;
		}
		for (let i = 0; i < values.length; i += 1) {
			const val = values[i];
			const seg = $.CreatePanel("Button", trackPanel, trackPanel.id + "_Seg_" + i);
			if (isValid(seg)) {
				seg.AddClass("HdiTrackSegment");
				seg.hittest = true;
				seg.SetPanelEvent("onactivate", function () {
					onSelect(val);
				});
				targetArray.push({ panel: seg, value: val });
			}
		}
	}

	function setSettingsModalOpen(open) {
		settingsModalOpen = !!(open && settingsAllowedActive);
		if (isValid(settingsHostPanel)) {
			try {
				settingsHostPanel.visible = settingsModalOpen;
				settingsHostPanel.hittest = settingsModalOpen;
				settingsHostPanel.hittestchildren = settingsModalOpen;
			} catch (e) {}
		}
		if (isValid(settingsBackdropPanel)) {
			try {
				settingsBackdropPanel.visible = settingsModalOpen;
				settingsBackdropPanel.hittest = settingsModalOpen;
			} catch (e) {}
		}
		if (isValid(settingsModalPanel)) {
			try {
				settingsModalPanel.visible = settingsModalOpen;
				settingsModalPanel.hittest = settingsModalOpen;
				settingsModalPanel.hittestchildren = settingsModalOpen;
			} catch (e) {}
		}
		if (settingsModalOpen) {
			if (!settingsHydrated && !userModifiedSettings) {
				settingsHydrateInFlight = false;
				hydrateSettingsFromHelper();
			}
			updateSettingsUiVisuals();
		}
	}

	function setEscMenuButtonVisible(visible) {
		if (isValid(toggleBtnPanel)) {
			try {
				toggleBtnPanel.visible = visible;
				toggleBtnPanel.hittest = visible;
			} catch (e) {}
		}
	}

	function ensureEscapeMenuButton(escMenu) {
		if (isValid(toggleBtnPanel)) {
			return toggleBtnPanel;
		}
		let existing = null;
		try {
			existing = escMenu.FindChildTraverse("HdiEscSettingsBtn");
		} catch (e) {}
		if (isValid(existing)) {
			toggleBtnPanel = existing;
			toggleSwatchPanel = existing.FindChildTraverse("HdiToggleSwatch");
			return existing;
		}

		let feedbackRow = null;
		try {
			const rows = escMenu.FindChildrenWithClassTraverse("FeedbackRow");
			if (rows && rows.length > 0 && isValid(rows[0])) {
				feedbackRow = rows[0];
			}
		} catch (e) {}
		if (!isValid(feedbackRow)) {
			try {
				const pf = escMenu.FindChildTraverse("PlayerFeedback");
				if (isValid(pf)) {
					feedbackRow = pf.GetParent();
				}
			} catch (e) {}
		}

		let settingsRow = null;
		try {
			const sRows = escMenu.FindChildrenWithClassTraverse("SettingsRow");
			if (sRows && sRows.length > 0 && isValid(sRows[0])) {
				settingsRow = sRows[0];
			}
		} catch (e) {}

		const menuContainer = isValid(feedbackRow)
			? feedbackRow.GetParent()
			: isValid(settingsRow)
				? settingsRow.GetParent()
				: null;
		if (!isValid(menuContainer)) {
			return null;
		}

		const btn = $.CreatePanel("Button", menuContainer, "HdiEscSettingsBtn");
		if (!isValid(btn)) {
			return null;
		}
		btn.AddClass("nav_menu_item");
		btn.AddClass("small");
		btn.hittest = true;
		btn.hittestchildren = false;
		btn.style.flowChildren = "right";
		btn.style.verticalAlign = "center";
		btn.style.marginTop = "4px";
		btn.style.marginBottom = "4px";

		const swatch = $.CreatePanel("Panel", btn, "HdiToggleSwatch");
		if (isValid(swatch)) {
			swatch.hittest = false;
			swatch.style.width = "12px";
			swatch.style.height = "12px";
			swatch.style.verticalAlign = "center";
			swatch.style.marginRight = "10px";
			swatch.style.borderRadius = "50%";
			swatch.style.backgroundColor = currentBorderColor();
			swatch.style.border = "1px solid #FFFFFFCC";
		}

		const lbl = $.CreatePanel("Label", btn, "HdiEscSettingsLabel");
		if (isValid(lbl)) {
			lbl.hittest = false;
			lbl.text = "Hero Damage Indicator Settings";
			lbl.style.verticalAlign = "center";
		}

		try {
			if (isValid(feedbackRow)) {
				menuContainer.MoveChildAfter(btn, feedbackRow);
			} else if (isValid(settingsRow)) {
				menuContainer.MoveChildBefore(btn, settingsRow);
			}
		} catch (e) {}

		log("Injected Escape Menu button 'Hero Damage Indicator Settings' below Player Feedback.");
		toggleBtnPanel = btn;
		toggleSwatchPanel = swatch;
		return btn;
	}

	function ensureSettingsUi() {
		if (settingsUiInitialized && isValid(toggleBtnPanel) && isValid(settingsModalPanel)) {
			return true;
		}
		const escMenu = findEscapeMenu();
		if (!isValid(escMenu)) {
			return false;
		}

		const escBtn = ensureEscapeMenuButton(escMenu);
		if (!isValid(escBtn)) {
			return false;
		}

		settingsHostPanel = escMenu.FindChildTraverse("HdiSettingsHost");
		if (!isValid(settingsHostPanel)) {
			settingsHostPanel = $.CreatePanel("Panel", escMenu, "HdiSettingsHost");
			if (isValid(settingsHostPanel)) {
				settingsHostPanel.AddClass("HdiSettingsHost");
				settingsHostPanel.hittest = false;
				settingsHostPanel.hittestchildren = false;
				settingsHostPanel.style.width = "100%";
				settingsHostPanel.style.height = "100%";
				settingsHostPanel.style.zIndex = "999";
			}
		}
		if (!isValid(settingsHostPanel)) {
			return false;
		}

		let loadedModal = settingsHostPanel.FindChildTraverse("HdiSettingsModal");
		if (!isValid(loadedModal)) {
			settingsHostPanel.BLoadLayout(SETTINGS_LAYOUT, false, false);
		}

		settingsBackdropPanel = settingsHostPanel.FindChildTraverse("HdiSettingsBackdrop");
		settingsModalPanel = settingsHostPanel.FindChildTraverse("HdiSettingsModal");
		if (!isValid(settingsModalPanel)) {
			return false;
		}

		wheelCursorPanel = settingsModalPanel.FindChildTraverse("HdiWheelCursor");
		previewRingPanel = settingsModalPanel.FindChildTraverse("HdiPreviewRing");
		previewWedgePanel = settingsModalPanel.FindChildTraverse("HdiPreviewWedge");
		previewSoulsPanel = settingsModalPanel.FindChildTraverse("HdiPreviewSouls");
		hexSwatchPanel = settingsModalPanel.FindChildTraverse("HdiHexSwatch");
		hexInputPanel = settingsModalPanel.FindChildTraverse("HdiHexInput");
		hexAlphaBadgeLabel = settingsModalPanel.FindChildTraverse("HdiHexAlphaBadge");
		shapeReadoutLabel = settingsModalPanel.FindChildTraverse("HdiShapeReadout");
		shapeCircleBtn = settingsModalPanel.FindChildTraverse("HdiShapeCircleBtn");
		shapeWedgeBtn = settingsModalPanel.FindChildTraverse("HdiShapeWedgeBtn");
		valueReadoutLabel = settingsModalPanel.FindChildTraverse("HdiValueReadout");
		alphaReadoutLabel = settingsModalPanel.FindChildTraverse("HdiAlphaReadout");
		holdReadoutLabel = settingsModalPanel.FindChildTraverse("HdiHoldReadout");
		fadeReadoutLabel = settingsModalPanel.FindChildTraverse("HdiFadeReadout");
		minDamageReadoutLabel = settingsModalPanel.FindChildTraverse("HdiMinDamageReadout");

		const wheelPanel = settingsModalPanel.FindChildTraverse("HdiColorWheel");
		if (isValid(wheelPanel)) {
			buildColorWheel(wheelPanel);
		}

		buildSegmentedTrack(
			settingsModalPanel.FindChildTraverse("HdiValueTrack"),
			[25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100],
			valueSegments,
			function (vPct) {
				setColorFromHsv(settings.hue, settings.sat, vPct / 100.0);
			}
		);

		buildSegmentedTrack(
			settingsModalPanel.FindChildTraverse("HdiAlphaTrack"),
			[0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100],
			alphaSegments,
			function (aPct) {
				setAlphaPct(aPct);
			}
		);

		buildSegmentedTrack(
			settingsModalPanel.FindChildTraverse("HdiHoldTrack"),
			[100, 200, 300, 450, 650, 850, 1000, 1250, 1500, 1750, 2000, 2500, 3000],
			holdSegments,
			function (ms) {
				setHoldMs(ms);
			}
		);

		buildSegmentedTrack(
			settingsModalPanel.FindChildTraverse("HdiFadeTrack"),
			[0, 100, 200, 350, 500, 650, 800, 1000, 1250, 1500],
			fadeSegments,
			function (ms) {
				setFadeMs(ms);
			}
		);

		buildSegmentedTrack(
			settingsModalPanel.FindChildTraverse("HdiMinDamageTrack"),
			[1, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100],
			minDamageSegments,
			function (dmg) {
				setMinDamage(dmg);
			}
		);

		const wireBtn = function (id, handler) {
			const btn = settingsModalPanel.FindChildTraverse(id);
			if (isValid(btn)) {
				btn.SetPanelEvent("onactivate", handler);
			}
		};

		escBtn.SetPanelEvent("onactivate", function () {
			setSettingsModalOpen(!settingsModalOpen);
		});
		if (isValid(settingsBackdropPanel)) {
			settingsBackdropPanel.SetPanelEvent("onactivate", function () {
				setSettingsModalOpen(false);
			});
		}
		wireBtn("HdiSettingsCloseBtn", function () {
			setSettingsModalOpen(false);
		});
		wireBtn("HdiDoneBtn", function () {
			setSettingsModalOpen(false);
		});
		wireBtn("HdiResetDefaultsBtn", function () {
			resetSettingsToDefaults();
		});
		wireBtn("HdiTestFadeBtn", function () {
			triggerPreviewCycle();
		});
		wireBtn("HdiShapeCircleBtn", function () {
			setShape("circle");
		});
		wireBtn("HdiShapeWedgeBtn", function () {
			setShape("wedge");
		});
		if (isValid(hexInputPanel)) {
			const handleHexEntry = function () {
				if (suppressHexInputEvent || !isValid(hexInputPanel)) {
					return;
				}
				try {
					setColorFromHex(hexInputPanel.text);
				} catch (e) {}
			};
			hexInputPanel.SetPanelEvent("ontextentrychange", handleHexEntry);
			hexInputPanel.SetPanelEvent("oninputsubmit", handleHexEntry);
		}
		wireBtn("HdiValueMinusBtn", function () {
			setColorFromHsv(settings.hue, settings.sat, settings.val - 0.05);
		});
		wireBtn("HdiValuePlusBtn", function () {
			setColorFromHsv(settings.hue, settings.sat, settings.val + 0.05);
		});
		wireBtn("HdiAlphaMinusBtn", function () {
			setAlphaPct(settings.alphaPct - 5);
		});
		wireBtn("HdiAlphaPlusBtn", function () {
			setAlphaPct(settings.alphaPct + 5);
		});
		wireBtn("HdiHoldMinusBtn", function () {
			setHoldMs(settings.holdMs - 50);
		});
		wireBtn("HdiHoldPlusBtn", function () {
			setHoldMs(settings.holdMs + 50);
		});
		wireBtn("HdiFadeMinusBtn", function () {
			setFadeMs(settings.fadeMs - 50);
		});
		wireBtn("HdiFadePlusBtn", function () {
			setFadeMs(settings.fadeMs + 50);
		});
		wireBtn("HdiMinDamageMinusBtn", function () {
			const prev =
				settings.minDamage <= 5
					? MIN_DAMAGE_THRESHOLD
					: Math.ceil(settings.minDamage / 5) * 5 - 5;
			setMinDamage(prev);
		});
		wireBtn("HdiMinDamagePlusBtn", function () {
			const next =
				settings.minDamage < 5 ? 5 : Math.floor(settings.minDamage / 5) * 5 + 5;
			setMinDamage(next);
		});

		settingsUiInitialized = true;
		setSettingsModalOpen(false);
		updateSettingsUiVisuals();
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

	function setRingState(idx, ring, active, instantClear) {
		if (!isValid(ring)) {
			return;
		}
		const gen = idx >= 0 ? slotStateGen[idx] : 0;
		try {
			ring.style.transitionProperty = "opacity";
			ring.style.transitionTimingFunction = "ease-out";
			if (active) {
				ring.style.transitionDuration = "0.0s";
				ring.style.opacity = "1.0";
				ring.SetHasClass("HdiInstantClear", false);
				ring.SetHasClass("HdiFadeOut", false);
				ring.SetHasClass("HdiActive", true);
				if (idx >= 0) {
					$.Schedule(SOULS_ARM_DELAY_SEC, function () {
						if (slotStateGen[idx] === gen && slotActive[idx] && isValid(ring)) {
							try {
								ring.style.transitionDuration = currentFadeCss();
							} catch (e) {}
						}
					});
				}
			} else if (instantClear || settings.fadeMs === 0) {
				ring.style.transitionDuration = "0.0s";
				ring.style.opacity = "0.0";
				ring.SetHasClass("HdiActive", false);
				ring.SetHasClass("HdiFadeOut", false);
				ring.SetHasClass("HdiInstantClear", true);
			} else {
				ring.style.transitionDuration = currentFadeCss();
				ring.style.opacity = "0.0";
				ring.SetHasClass("HdiActive", false);
				ring.SetHasClass("HdiInstantClear", false);
				ring.SetHasClass("HdiFadeOut", false);
			}
		} catch (e) {}
	}

	function setSoulsBoxState(idx, souls, soulsLabel, active, instantClear) {
		const gen = idx >= 0 ? (slotStateGen[idx] += 1) : 0;
		const fadeCss = currentFadeCss();
		const fadeSec = currentFadeSec();
		if (isValid(souls)) {
			try {
				souls.style.transitionProperty = "background-color";
				souls.style.transitionTimingFunction = "ease-out";
				if (active) {
					souls.style.transitionDuration = "0.0s";
					souls.style.backgroundColor = currentBorderColor();
					if (idx >= 0) {
						$.Schedule(SOULS_ARM_DELAY_SEC, function () {
							if (slotStateGen[idx] === gen && slotActive[idx] && isValid(souls)) {
								try {
									souls.style.transitionDuration = currentFadeCss();
								} catch (e) {}
							}
						});
					}
				} else if (instantClear || settings.fadeMs === 0) {
					souls.style.transitionDuration = "0.0s";
					souls.style.backgroundColor = null;
				} else {
					souls.style.transitionDuration = fadeCss;
					souls.style.backgroundColor = null;
				}
			} catch (e) {}
		}
		if (isValid(soulsLabel)) {
			try {
				if (active) {
					soulsLabel.style.washColor = SOULS_TEXT_WASH_ACTIVE;
					soulsLabel.style.textShadow = SOULS_TEXT_SHADOW_ACTIVE;
				} else if (instantClear || idx < 0 || settings.fadeMs === 0) {
					soulsLabel.style.washColor = null;
					soulsLabel.style.textShadow = null;
				} else {
					$.Schedule(fadeSec, function () {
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
		setRingState(-1, ring, false, true);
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
		setSoulsBoxState(idx, souls, soulsLabel, active, instantClear);
		setRingState(idx, ring, active, instantClear);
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
					}
				}
				cachedRings[idx] = ring;
				positionRingBehindPortrait(ring);
				styleRingPanel(ring);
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
			const spectating = isSpectating(root);
			const stagingAllowed = !spectating && isStagingSettingsAllowed(root);
			const canShowSettings = spectating || stagingAllowed;

			if (canShowSettings) {
				if (!settingsAllowedActive) {
					settingsAllowedActive = true;
					settingsHydrated = false;
					settingsHydrateInFlight = false;
					userModifiedSettings = false;
					hydratedParts.r = null;
					hydratedParts.g = null;
					hydratedParts.b = null;
					hydratedParts.alpha = null;
					hydratedParts.shape = null;
					hydratedParts.holdMs = null;
					hydratedParts.fadeMs = null;
					hydratedParts.minDamage = null;
					if (stagingAllowed) {
						hydrateSettingsFromHelper();
					}
				}
				const probeNow = Date.now();
				if (!settingsUiInitialized && probeNow - lastSettingsUiProbeMs >= 500) {
					lastSettingsUiProbeMs = probeNow;
					ensureSettingsUi();
				}
				setEscMenuButtonVisible(true);
				if (settingsModalOpen && !isEscapeMenuShowing()) {
					setSettingsModalOpen(false);
				}
			} else if (settingsAllowedActive) {
				settingsAllowedActive = false;
				setSettingsModalOpen(false);
				setEscMenuButtonVisible(false);
			} else {
				setEscMenuButtonVisible(false);
			}

			if (spectating) {
				if (!spectatorActive) {
					spectatorActive = true;
					settingsHydrateInFlight = false;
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
			} else if (stagingAllowed && settingsModalOpen) {
				// Poll quickly while settings modal is open in Hideout so ESC dismisses it promptly.
				nextDelay = 0.25;
			}
		} catch (e) {}

		$.Schedule(nextDelay, pollTick);
	}

	log("Loaded hdi_bridge.js (waiting for spectator/replay mode; default fade " + FADE_OUT_DURATION + ").");
	$.Schedule(INERT_CHECK_INTERVAL_SEC, pollTick);
})();
