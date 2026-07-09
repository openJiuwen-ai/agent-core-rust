"""Integration test for jiuwenrust_core PyO3 bindings.

Verifies that all core types are accessible from Python and behave correctly.
Run from: jiuwenrust_core/core/tests/
"""

import jiuwenrust_core as oj


def test_status_code():
    # PyO3 enums expose their discriminant as int via __int__
    assert int(oj.PyStatusCode.Success) == 0
    assert int(oj.PyStatusCode.Error) == -1
    assert int(oj.PyStatusCode.ModelServiceConfigError) == 181000
    assert int(oj.PyStatusCode.ToolExecutionError) == 182100


def test_task_status():
    assert oj.PyTaskStatus.Submitted.value == "submitted"
    assert oj.PyTaskStatus.Working.value == "working"
    assert oj.PyTaskStatus.Completed.value == "completed"
    assert oj.PyTaskStatus.Failed.value == "failed"
    assert oj.PyTaskStatus.InputRequired.value == "input-required"
    assert oj.PyTaskStatus.Canceled.value == "canceled"


def test_operation_mode():
    # No direct value access, just verify they exist
    assert oj.PyOperationMode.Local is not None
    assert oj.PyOperationMode.Sandbox is not None


def test_base_card():
    card = oj.PyBaseCard(name="test_card", description="a test card")
    assert card.id is not None and len(card.id) > 0
    assert card.name == "test_card"
    assert card.description == "a test card"

    assert "id=" in card.to_str()
    assert "name=" in card.to_str()


def test_agent_card():
    card = oj.PyAgentCard(id="agent-1", name="MyAgent", description="An agent")
    assert card.id == "agent-1"
    assert card.name == "MyAgent"
    assert card.description == "An agent"


def test_tool_card():
    card = oj.PyToolCard(id="tool-1", name="search", description="search the web")
    assert card.id == "tool-1"
    assert card.name == "search"
    assert card.description == "search the web"
    assert card.input_params == "{}"  # default empty

    card_with_params = oj.PyToolCard(
        id="tool-2", name="calc",
        description="do math",
        input_params={"type": "object", "properties": {"q": {"type": "string"}}},
    )
    params = card_with_params.input_params
    assert "type" in params
    assert "object" in params

    tool_info = card_with_params.tool_info()
    assert tool_info.name == "calc"
    assert tool_info.description == "do math"


def test_tool_info():
    info = oj.PyToolInfo.__new__(oj.PyToolInfo)  # Can't create directly
    # Use via ToolCard.tool_info()
    card = oj.PyToolCard(id="t1", name="search", description="search", input_params={"type": "object"})
    info = card.tool_info()
    openai_tool = info.to_openai_tool()
    assert "function" in openai_tool
    assert '"name"' in openai_tool
    assert '"search"' in openai_tool


def test_model_client_config():
    config = oj.PyModelClientConfig(
        client_provider="OpenAI",
        api_key="sk-test",
        api_base="https://api.openai.com/v1",
    )
    assert config.client_provider == "OpenAI"
    assert config.api_key == "sk-test"
    assert config.api_base == "https://api.openai.com/v1"
    assert config.verify_ssl == False

    config_ssl = oj.PyModelClientConfig(
        client_provider="OpenAI",
        api_key="sk-test",
        api_base="https://api.openai.com/v1",
        verify_ssl=True,
    )
    assert config_ssl.verify_ssl == True

    config_headers = oj.PyModelClientConfig(
        client_provider="OpenAI",
        api_key="sk-test",
        api_base="https://api.openai.com/v1",
        custom_headers={"X-Custom": "value"},
    )
    assert config_headers.client_provider == "OpenAI"


def test_model_request_config():
    config = oj.PyModelRequestConfig(model="gpt-4")
    assert config.model == "gpt-4"
    assert config.temperature == 0.7
    assert config.top_p == 0.1

    config_custom = oj.PyModelRequestConfig(model="gpt-4", temperature=0.5, top_p=0.9)
    assert config_custom.temperature == 0.5
    assert config_custom.top_p == 0.9


def test_output_schema():
    llm_out = oj.PyOutputSchema.llm_output("hello world")
    assert llm_out.rtype == "llm_output"
    assert llm_out.index == 0
    payload = llm_out.payload
    assert "content" in payload
    assert "hello world" in payload

    answer = oj.PyOutputSchema.answer("final result")
    assert answer.rtype == "answer"
    assert "output" in answer.payload

    error = oj.PyOutputSchema.error("something went wrong")
    assert error.rtype == "error"
    assert "error" in error.payload or "something went wrong" in error.payload

    tool_call = oj.PyOutputSchema.tool_call("search", {"q": "rust"})
    assert tool_call.rtype == "tool_call"
    assert "search" in tool_call.payload

    tool_result = oj.PyOutputSchema.tool_result("search", "found 3", {"q": "rust"})
    assert tool_result.rtype == "tool_result"
    assert "found 3" in tool_result.payload


def test_sys_operation_card():
    card = oj.PySysOperationCard(mode="Local", work_dir="/workspace")
    assert card.id is not None and len(card.id) > 0
    assert card.mode == "Local"

    sandbox_card = oj.PySysOperationCard(mode="Sandbox")
    assert sandbox_card.mode == "Sandbox"


def test_local_work_config():
    config = oj.PyLocalWorkConfig(work_dir="/tmp")
    assert config.work_dir == "/tmp"

    config_none = oj.PyLocalWorkConfig()
    assert config_none.work_dir is None


def test_react_agent_config():
    config = oj.PyReActAgentConfig()
    assert config.max_iterations > 0

    config2 = config.configure_model_client(
        provider="OpenAI",
        api_key="sk-test",
        api_base="https://api.openai.com/v1",
        model_name="gpt-4",
        verify_ssl=True,
    )
    assert config2.model_name == "gpt-4"
    assert config2.api_key == "sk-test"
    assert config2.api_base == "https://api.openai.com/v1"

    config3 = config.configure_max_iterations(5)
    assert config3.max_iterations == 5


def test_react_agent():
    card = oj.PyAgentCard(id="test-agent", name="TestAgent", description="A test agent")
    agent = oj.PyReActAgent(card)
    agent_card = agent.card
    assert agent_card.id == "test-agent"
    assert agent_card.name == "TestAgent"

    ability_mgr = agent.ability_manager
    assert ability_mgr is not None


def test_runner():
    mgr = oj.PyRunner.resource_mgr()
    assert mgr is not None

    tool_card = oj.PyToolCard(id="t1", name="test_tool", description="a test tool")
    result = mgr.add_tool(tool_card)
    assert "test_tool" in result


def test_resource_mgr():
    # Use PyRunner.resource_mgr() instead of constructing PyResourceMgr directly
    mgr = oj.PyRunner.resource_mgr()
    tool_card = oj.PyToolCard(id="t1", name="search", description="search tool")
    result = mgr.add_tool(tool_card)
    assert "search" in result

    sysop_card = oj.PySysOperationCard(mode="Local", work_dir="/tmp")
    result = mgr.add_sys_operation(sysop_card)
    assert sysop_card.id in result


if __name__ == "__main__":
    tests = [
        test_status_code,
        test_task_status,
        test_operation_mode,
        test_base_card,
        test_agent_card,
        test_tool_card,
        test_model_client_config,
        test_model_request_config,
        test_output_schema,
        test_sys_operation_card,
        test_local_work_config,
        test_react_agent_config,
        test_react_agent,
        test_runner,
        test_resource_mgr,
    ]

    passed = 0
    failed = 0
    for test in tests:
        name = test.__name__
        try:
            test()
            print(f"  PASS: {name}")
            passed += 1
        except Exception as e:
            print(f"  FAIL: {name} — {e}")
            failed += 1

    print(f"\n{passed} passed, {failed} failed out of {len(tests)} tests")
    if failed > 0:
        exit(1)
