"""`openjiuwen.core.workflow` bindings."""

from .._rust import (
    ArrayCondition,
    BranchComponent,
    BranchRouter,
    End,
    ExpressionCondition,
    FuncCondition,
    IntentDetectionComponent,
    LLMComponent,
    NumberCondition,
    QuestionerComponent,
    ToolComponent,
    Workflow,
    WorkflowCard,
    WorkflowComponent,
    generate_workflow_key,
)

__all__ = [
    "ArrayCondition",
    "BranchComponent",
    "BranchRouter",
    "End",
    "ExpressionCondition",
    "FuncCondition",
    "IntentDetectionComponent",
    "LLMComponent",
    "NumberCondition",
    "QuestionerComponent",
    "ToolComponent",
    "Workflow",
    "WorkflowCard",
    "WorkflowComponent",
    "generate_workflow_key",
    "workflow_provider",
]


def workflow_provider(func):
    """Mark a factory as a workflow provider."""
    func.__workflow_provider__ = True
    return func
