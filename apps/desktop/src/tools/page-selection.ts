import { create } from "zustand"
/** Pages ticked in the organizer; dialogs offer them as the default range. */
export const useSelectedPages = create<{ doc: number | null; pages: number[] }>(() => ({ doc: null, pages: [] }))
export const selectedPages = (doc: number) => (useSelectedPages.getState().doc === doc ? useSelectedPages.getState().pages : [])
