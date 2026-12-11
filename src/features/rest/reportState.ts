import { createSignal } from "solid-js";

export interface ReportTarget { collectionId: string; folderId: string | null; title: string }
export const [reportTarget, setReportTarget] = createSignal<ReportTarget | null>(null);
export const openReport = (collectionId: string, folderId: string | null, title: string) => setReportTarget({ collectionId, folderId, title });
