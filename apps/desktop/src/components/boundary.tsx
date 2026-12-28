import { TriangleAlert } from "lucide-react"
import { Component, type ReactNode } from "react"
import { Button } from "@/components/ui/button"
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty"

/** Keeps trouble with one document away from the rest of the window. */
export class Boundary extends Component<{ children: ReactNode; onClose: () => void }, { failed: boolean }> {
  state = { failed: false }
  static getDerivedStateFromError = () => ({ failed: true })
  render() {
    if (!this.state.failed) return this.props.children
    return (
      <Empty className="flex-1">
        <EmptyHeader>
          <EmptyMedia variant="icon"><TriangleAlert /></EmptyMedia>
          <EmptyTitle>This document could not be shown</EmptyTitle>
          <EmptyDescription>Your other documents are fine. You can try again, or close this one.</EmptyDescription>
        </EmptyHeader>
        <EmptyContent>
          <div className="flex gap-2">
            <Button variant="outline" onClick={this.props.onClose}>Close It</Button>
            <Button onClick={() => this.setState({ failed: false })}>Try Again</Button>
          </div>
        </EmptyContent>
      </Empty>
    )
  }
}
