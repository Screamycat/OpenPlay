import { contextBridge, ipcRenderer, webFrame } from "electron";

contextBridge.exposeInMainWorld("openplayAPI", {
  osPlatform: process.platform,
  invoke: (command: string, args?: any) => {
    return ipcRenderer.invoke("openplay:invoke", command, args);
  },
  listen: (event: string, callback: (eventData: { payload: any }) => void) => {
    const handler = (_: any, data: { event: string; payload: any }) => {
      if (data.event === event) {
        callback({ payload: data.payload });
      }
    };
    ipcRenderer.on("openplay:event", handler);
    return () => {
      ipcRenderer.removeListener("openplay:event", handler);
    };
  },
  convertFileSrc: (filePath: string): string => {
    if (!filePath) return "";
    if (
      filePath.startsWith("http://") ||
      filePath.startsWith("https://") ||
      filePath.startsWith("data:") ||
      filePath.startsWith("blob:") ||
      filePath.startsWith("asset:") ||
      filePath.startsWith("openplay://")
    ) {
      return filePath;
    }
    const withoutVerbatim = filePath.replace(/^\\\\\?\\/, "");
    const normalized = withoutVerbatim.replace(/\\/g, "/");
    const leadingSlash = normalized.startsWith("/") ? normalized : "/" + normalized;
    const encoded = encodeURI(leadingSlash).replace(/#/g, "%23").replace(/\?/g, "%3F");
    return `openplay://file${encoded}`;
  },
  setZoomFactor: (factor: number): void => {
    const clamped = Math.max(0.5, Math.min(2.0, Number.isFinite(factor) ? factor : 1.0));
    webFrame.setZoomFactor(clamped);
  },
  getZoomFactor: (): number => {
    return webFrame.getZoomFactor();
  },
  minimize: () => ipcRenderer.invoke("openplay:window:minimize"),
  restore: () => ipcRenderer.invoke("openplay:window:restore"),
  maximize: () => ipcRenderer.invoke("openplay:window:maximize"),
  close: () => ipcRenderer.invoke("openplay:window:close"),
  isMaximized: () => ipcRenderer.invoke("openplay:window:isMaximized"),
  setFullscreen: (enabled: boolean, displayId?: string) =>
    ipcRenderer.invoke("openplay:window:setFullscreen", enabled, displayId),
  isFullscreen: () => ipcRenderer.invoke("openplay:window:isFullscreen"),
  getDisplays: () => ipcRenderer.invoke("openplay:window:getDisplays"),
  getAudioOutputs: () => ipcRenderer.invoke("openplay:audio:getOutputs"),
  setAudioOutput: (sinkId?: string) => ipcRenderer.invoke("openplay:audio:setOutput", sinkId),
  restoreAudioOutput: () => ipcRenderer.invoke("openplay:audio:restore"),
});
