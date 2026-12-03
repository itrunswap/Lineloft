---
title: AI Agents in Lineloft
description: Compare Lineloft Agent, External Agents, and Terminal Threads.
---

# Agents

Lineloft supports three agent paths. Choose the path based on how you want agentic work to run.

| Agent path                                | Runs in                                             | Uses                                                                                            | Best when                                                                              |
| ----------------------------------------- | --------------------------------------------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| [Lineloft Agent](./lineloft-agent.md)     | [Agent Panel](./agent-panel.md) and Threads Sidebar | Lineloft-configured LLM providers, native tools, skills, [instructions](./instructions.md), MCP | You want Lineloft's native agent integration                                           |
| [External Agents](./external-agents.md)   | Agent Panel and Threads Sidebar                     | ACP agent process and its own auth/config                                                       | You want Claude, Codex, OpenCode, Copilot, Cursor, Pi, or another ACP-integrated agent |
| [Terminal Threads](./terminal-threads.md) | Threads Sidebar and terminal                        | Native CLI/TUI auth/config                                                                      | You want the tool's command-line experience organized in Lineloft                      |

An agent path is sometimes called a harness. It is the way agentic work is started, displayed, configured, and controlled in Lineloft.

## Agent Path vs. LLM Provider {#agent-path-vs-llm-provider}

| Question                                       | Start here                          |
| ---------------------------------------------- | ----------------------------------- |
| Which agent or CLI should run the work?        | This page                           |
| Which model should power Lineloft AI features? | [LLM Providers](./llm-providers.md) |

The [Lineloft Agent](./lineloft-agent.md) uses models configured in Lineloft. [External Agents](./external-agents.md) and [Terminal Threads](./terminal-threads.md) may use their own model setup.

## Thread Types {#thread-types}

Threads are the units shown in the [Threads Sidebar](./parallel-agents.md#threads-sidebar). Thread types include:

- [Lineloft Agent](./lineloft-agent.md) threads
- [External Agent](./external-agents.md) threads
- [Terminal Threads](./terminal-threads.md)

Use [Parallel Agents](./parallel-agents.md) to run and manage multiple threads at once.
