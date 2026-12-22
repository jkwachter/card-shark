"""Card games for research on imperfect information."""

from cardshark._native import __version__
from cardshark.agents.policy import Agent, LinearPolicy, Policy
from cardshark.env.env import Env, VecEnv
from cardshark.env.make import make, make_vec
from cardshark.env.spec import GameSpec
from cardshark.env.step import Step, VecStep
from cardshark.errors import BuffersExhausted, IllegalActionError, StaleStepError
from cardshark.solver import (BestResponse, Evaluation, Situation, Solution, TabularPolicy, best_response,
                              exploitability, nash_conv, solve)
from cardshark.train.learner import Batch, Learner, TrainingContext
from cardshark.train.rules import (AllOf, AnyOf, ExploitabilityAtMost, Plateau, StepLimit, TimeLimit,
                                   WinRateAtLeast)
from cardshark.train.trainer import Look, Trainer, TrainingResult

__all__ = ["Agent", "AllOf", "AnyOf", "Batch", "BestResponse", "BuffersExhausted", "Env", "Evaluation",
           "ExploitabilityAtMost", "GameSpec", "IllegalActionError", "Learner", "LinearPolicy", "Look", "Policy",
           "Situation", "Solution", "StaleStepError", "Step", "StepLimit", "TabularPolicy", "TimeLimit", "Trainer",
           "TrainingContext", "TrainingResult", "VecEnv", "VecStep", "__version__", "best_response", "exploitability",
           "make", "make_vec", "nash_conv", "solve"]
