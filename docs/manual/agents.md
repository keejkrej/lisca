# Drive LiSCA with Claude Code

The installed LiSCA desktop app includes a native MCP mode. Your client starts the executable and exchanges MCP messages over standard input and output.

## Connect once

1. Open **Settings** in LiSCA and find **MCP**.
2. Click **Copy client config** and add the `lisca` entry to your client's MCP configuration.
3. Reconnect the client. The copied configuration starts LiSCA with `--mcp --window`, which opens a window for that session.

Use the window opened by the client when you and the agent work on the same workspace. Close any other LiSCA window that has that workspace open. Closing the client session closes its window. To run without a window, remove `--window` from the configuration.

You can now ask, for example:

> Use LiSCA to detect the grid on Pos41, save the alignment, crop the ROIs, and show me the task progress.

## What the agent can do

The agent can scan sources, detect and save pattern grids, crop ROIs, read and write annotations, build label-free reference sets, classify cells, start analysis, and inspect task progress. Refresh the client-launched window's Task Center to see work started by the agent. Keep the MCP session open until running crop and analysis tasks finish.

MCP performs backend actions; it does not move your mouse or click through the UI. Open the relevant Align, Annotate, or Analysis view to inspect the result. Some views need a reload to show files changed by the agent.

## Pause, take over, and hand back

When an agent starts changing a workspace in the client-launched window, LiSCA shows an activity indicator in the top bar with the current operation and progress. It stays visible across stages.

- **Pause** safely cancels the active long operation and prevents further agent writes. The operation does not resume from a partial crop; a later operation starts a new task.
- **Take over** gives you write control. Workflow controls are inert while the agent is running or paused; taking over re-enables them. Agent writes are refused while you edit.
- **Stop** cancels the active operation and ends the agent's ownership of the workspace.
- **Hand back** explicitly returns control after your edits. The agent can query the new workspace revision with `control_status` instead of assuming its earlier state is unchanged.

Only one workspace mutation runs at a time. Reads remain available during agent work. If you try to edit while the agent has control, LiSCA asks you to take over first rather than silently overwriting either side's work.

## Local label-free inference

For label-free assays without OpenRouter:

1. Install and start [Ollama](https://ollama.com/).
2. Run `ollama pull embeddinggemma-2`.
3. In LiSCA, open **Settings → Inference → Local Ollama**.

Reference frames and trajectory probes then stay on your machine. LiSCA uses `http://127.0.0.1:11434` by default; `LISCA_OLLAMA_URL` can point at another local server. Reference sets are tied to the embedding provider, so rebuild them after switching between Ollama and OpenRouter.

To return to cloud inference, choose **OpenRouter** in Settings and save your API key.
