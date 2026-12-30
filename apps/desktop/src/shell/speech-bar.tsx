import { Pause, Play, SkipBack, SkipForward, X } from "lucide-react"
import { useEffect, useState } from "react"
import { Choice, IconButton } from "@/components/parts"
import { setPrefs } from "@/lib/docs"
import { useStore } from "@/lib/store"
import { pauseReading, sayAgain, skipSentence, stopReading, useSpeech, voices } from "@/viewer/speech"

const SPEEDS = [[0.75, "Slow"], [1, "Normal"], [1.25, "Faster"], [1.5, "Fast"], [2, "Very Fast"]] as const

export function SpeechBar() {
  const now = useSpeech((s) => s.now)
  const reading = !!now
  const open = useStore((s) => s.tabs.some((t) => t.id === now?.doc))
  const { voice, voice_speed } = useStore((s) => s.prefs)
  const [list, setList] = useState(voices)
  useEffect(() => {
    const load = () => setList(voices())
    load()
    speechSynthesis.addEventListener("voiceschanged", load)
    return () => speechSynthesis.removeEventListener("voiceschanged", load)
  }, [reading])
  useEffect(() => {
    if (now && !open) stopReading()
  }, [now, open])
  if (!now) return null
  const current = list.find((v) => v.voiceURI === voice) ?? list.find((v) => v.default) ?? list[0]
  return (
    <div className="bg-background centre-line h-[var(--bar)] shrink-0 border-b px-2 [--mid:92px]" data-bar="speech" role="toolbar" aria-label="Read Aloud">
      <div className="flex gap-2">
        <Choice label="Voice" className="w-56" value={current?.voiceURI ?? ""} onChange={(voice) => (setPrefs({ voice }), sayAgain())} options={list.map((v) => [v.voiceURI, v.name.replace(/^Microsoft /, "")])} />
      </div>
      <div className="flex gap-1" data-center data-mirror>
        <IconButton icon={SkipBack} label="Previous Sentence" onClick={() => void skipSentence(-1)} />
        <IconButton icon={now.playing ? Pause : Play} label={now.playing ? "Pause" : "Go On"} onClick={pauseReading} />
        <IconButton icon={SkipForward} label="Next Sentence" onClick={() => void skipSentence(1)} />
      </div>
      <div className="flex justify-end gap-2">
        <Choice label="Speed" className="w-28" value={voice_speed} onChange={(voice_speed) => (setPrefs({ voice_speed }), sayAgain())} options={SPEEDS} />
        <IconButton icon={X} label="Stop Reading" onClick={stopReading} />
      </div>
    </div>
  )
}
