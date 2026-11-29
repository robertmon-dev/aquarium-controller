import { Component, type ReactNode } from "react";

interface LoadBoundaryProps {
  fallback: (retry: () => void) => ReactNode;
  onRetry: () => void;
  children: ReactNode;
}

interface LoadBoundaryState {
  failed: boolean;
}

export class LoadBoundary extends Component<
  LoadBoundaryProps,
  LoadBoundaryState
> {
  state: LoadBoundaryState = { failed: false };

  static getDerivedStateFromError(): LoadBoundaryState {
    return { failed: true };
  }

  private retry = () => {
    this.props.onRetry();
    this.setState({ failed: false });
  };

  render() {
    return this.state.failed
      ? this.props.fallback(this.retry)
      : this.props.children;
  }
}
