// What the Settings page says about automatic capture and starting with
// Windows. Kept apart from the page so the wording can be tested.

import type { AutoCaptureStatus, AutostartStatus, RecorderStatus } from "./types";

/** Where "record fights" stands, in one sentence. */
export function recorderLine(recorder: RecorderStatus, capturing: boolean): string {
  if (!recorder.ffmpeg) {
    return recorder.enabled
      ? "On, but ffmpeg was not found, so nothing will be recorded. Install ffmpeg and make sure it is on PATH."
      : "Off. ffmpeg was not found on PATH; it is needed to record.";
  }
  if (!recorder.enabled) return "Off.";
  return capturing
    ? "On: the next fight will be recorded."
    : "On. Fights are only seen while a capture is running.";
}

/** One sentence on where "capture while the game runs" stands. */
export function autoCaptureLine(status: AutoCaptureStatus): string {
  switch (status.state) {
    case "off":
      return "Off. A capture starts only when you press Start capture.";
    case "needsAdmin":
      return "On, but this copy of the app has no administrator rights, so it cannot capture.";
    case "waitingForGame":
      return "On. Waiting for the game to start.";
    case "capturing":
      return "On. Recording this run of the game; the capture ends when the game exits.";
    case "manualCapture":
      return "On. A capture you started is running and is left alone.";
    case "paused":
      return "On, paused: you stopped the capture. It starts again the next time the game starts.";
    case "starting":
      return status.error
        ? `On. The capture could not start (${status.error}). Trying again shortly.`
        : "On. Starting a capture.";
  }
}

/** One sentence on where "start with Windows" stands. */
export function autostartLine(status: AutostartStatus): string {
  if (!status.supported) return "Only available on Windows.";
  if (!status.enabled) return "Off. The app runs only when you open it.";
  if (!status.pointsHere) {
    const other = status.command ? ` (${status.command})` : "";
    return `On, but it starts another copy of the app${other}. Switch it off and on again to use this one.`;
  }
  return "On. The app starts in the notification area when you sign in, with administrator rights and without a prompt.";
}

/**
 * What the two switches still lack to record every run of the game unasked;
 * null when nothing is missing or automatic capture is off.
 */
export function automationGap(
  autoCapture: AutoCaptureStatus,
  autostart: AutostartStatus,
): string | null {
  if (!autoCapture.enabled) {
    return autostart.enabled
      ? "The app starts with Windows but records nothing by itself: automatic capture is off."
      : null;
  }
  if (autostart.supported && !(autostart.enabled && autostart.pointsHere)) {
    return "The game is recorded only while this app is running. Switch on Start with Windows to have it always running.";
  }
  return null;
}
